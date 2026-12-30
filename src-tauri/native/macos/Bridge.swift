// System APIs that only Swift reaches cleanly (UserNotifications, WidgetKit), behind C symbols.
// build.rs compiles this into a static library; src/native.rs calls it. A function that returns
// text returns a JSON string, which the caller frees with shuo_free.
import Foundation
import UserNotifications
import WidgetKit

public typealias ShuoNotifyCallback = @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>) -> Void

private func json(_ value: [String: Any]) -> UnsafeMutablePointer<CChar>? {
    let data = (try? JSONSerialization.data(withJSONObject: value)) ?? Data("{}".utf8)
    return strdup(String(decoding: data, as: UTF8.self))
}

private func failure(_ message: String) -> UnsafeMutablePointer<CChar>? {
    json(["ok": false, "error": message])
}

/// UNUserNotificationCenter raises an exception outside an app bundle (`cargo run`, `tauri dev`).
private var bundled: Bool {
    Bundle.main.bundleIdentifier != nil && Bundle.main.bundleURL.pathExtension == "app"
}

private let notBundled = "not running from an app bundle"

@_cdecl("shuo_free")
public func shuoFree(_ text: UnsafeMutablePointer<CChar>?) {
    free(text)
}

// MARK: Notifications

private final class NotifyDelegate: NSObject, UNUserNotificationCenterDelegate {
    static let shared = NotifyDelegate()
    var callback: ShuoNotifyCallback?

    /// Banners also show while the app is in front.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }

    /// `default` is a click on the notification itself, `dismiss` its close button; anything else
    /// is the id of one of its buttons.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let action: String
        switch response.actionIdentifier {
        case UNNotificationDefaultActionIdentifier: action = "default"
        case UNNotificationDismissActionIdentifier: action = "dismiss"
        default: action = response.actionIdentifier
        }
        response.notification.request.identifier.withCString { id in
            action.withCString { name in callback?(id, name) }
        }
        completionHandler()
    }
}

/// Must run before the app finishes launching to receive the click that launched it.
@_cdecl("shuo_notify_init")
public func shuoNotifyInit(_ callback: ShuoNotifyCallback) {
    guard bundled else { return }
    NotifyDelegate.shared.callback = callback
    UNUserNotificationCenter.current().delegate = NotifyDelegate.shared
}

private func name(_ status: UNAuthorizationStatus) -> String {
    switch status {
    case .authorized: return "authorized"
    case .denied: return "denied"
    case .notDetermined: return "notDetermined"
    case .provisional: return "provisional"
    default: return "unknown"
    }
}

/// Blocks for up to 5 seconds.
@_cdecl("shuo_notify_status")
public func shuoNotifyStatus() -> UnsafeMutablePointer<CChar>? {
    guard bundled else { return failure(notBundled) }
    let done = DispatchSemaphore(value: 0)
    var out: [String: Any] = ["ok": false, "error": "macOS did not answer"]
    UNUserNotificationCenter.current().getNotificationSettings { settings in
        let style: String
        switch settings.alertStyle {
        case .banner: style = "banner"
        case .alert: style = "alert"
        default: style = "none"
        }
        out = [
            "ok": true,
            "status": name(settings.authorizationStatus),
            "alert": settings.alertSetting == .enabled,
            "sound": settings.soundSetting == .enabled,
            "style": style,
        ]
        done.signal()
    }
    _ = done.wait(timeout: .now() + 5)
    return json(out)
}

/// Shows the system's permission prompt the first time; blocks until the user answers.
@_cdecl("shuo_notify_authorize")
public func shuoNotifyAuthorize() -> UnsafeMutablePointer<CChar>? {
    guard bundled else { return failure(notBundled) }
    let done = DispatchSemaphore(value: 0)
    var out: [String: Any] = ["ok": false, "error": "no answer within 5 minutes"]
    UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { granted, error in
        if let error {
            out = ["ok": false, "error": "\(error.localizedDescription) (\((error as NSError).domain) \((error as NSError).code))"]
        } else {
            out = ["ok": true, "granted": granted]
        }
        done.signal()
    }
    _ = done.wait(timeout: .now() + 300)
    return json(out)
}

private struct Post: Decodable {
    struct Action: Decodable {
        let id: String
        let title: String
    }

    let id: String
    let title: String
    let subtitle: String?
    let body: String
    /// Notifications with the same thread are grouped in Notification Center.
    let thread: String?
    let actions: [Action]?
    /// Path of an image file; it is copied, since the system moves an attachment away.
    let image: String?
}

private var categories: [String: UNNotificationCategory] = [:]
private let categoriesLock = NSLock()

/// macOS takes a notification's buttons from a category registered beforehand, so each distinct
/// set of buttons becomes one category, named after its contents.
private func category(for actions: [Post.Action]) -> String {
    var hash: UInt64 = 0xcbf2_9ce4_8422_2325
    for byte in actions.map({ "\($0.id)\u{1f}\($0.title)" }).joined(separator: "\u{1e}").utf8 {
        hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01b3
    }
    let id = "shuo." + String(hash, radix: 16)
    categoriesLock.lock()
    defer { categoriesLock.unlock() }
    if categories[id] == nil {
        categories[id] = UNNotificationCategory(
            identifier: id,
            actions: actions.map { UNNotificationAction(identifier: $0.id, title: $0.title, options: []) },
            intentIdentifiers: [],
            options: [.customDismissAction]
        )
        UNUserNotificationCenter.current().setNotificationCategories(Set(categories.values))
    }
    return id
}

/// Blocks for up to 10 seconds. `attachment` in the reply says whether the image was attached.
@_cdecl("shuo_notify_post")
public func shuoNotifyPost(_ payload: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
    guard bundled else { return failure(notBundled) }
    guard let post = try? JSONDecoder().decode(Post.self, from: Data(String(cString: payload).utf8)) else {
        return failure("invalid payload")
    }
    let content = UNMutableNotificationContent()
    content.title = post.title
    if let subtitle = post.subtitle { content.subtitle = subtitle }
    content.body = post.body
    content.sound = .default
    if let thread = post.thread { content.threadIdentifier = thread }
    if let actions = post.actions, !actions.isEmpty {
        content.categoryIdentifier = category(for: actions)
    }
    var attachmentError: String?
    if let image = post.image {
        let source = URL(fileURLWithPath: image)
        let copy = FileManager.default.temporaryDirectory
            .appendingPathComponent("shuo-\(UUID().uuidString).\(source.pathExtension)")
        do {
            try FileManager.default.copyItem(at: source, to: copy)
            content.attachments = [try UNNotificationAttachment(identifier: "image", url: copy, options: nil)]
        } catch {
            attachmentError = error.localizedDescription
        }
    }
    let done = DispatchSemaphore(value: 0)
    var out: [String: Any] = ["ok": false, "error": "macOS did not answer"]
    let request = UNNotificationRequest(identifier: post.id, content: content, trigger: nil)
    UNUserNotificationCenter.current().add(request) { error in
        if let error {
            out = ["ok": false, "error": "\(error.localizedDescription) (\((error as NSError).domain) \((error as NSError).code))"]
        } else {
            out = ["ok": true, "attachment": post.image != nil && attachmentError == nil]
            if let attachmentError { out["attachmentError"] = attachmentError }
        }
        done.signal()
    }
    _ = done.wait(timeout: .now() + 10)
    return json(out)
}

// MARK: Widgets

/// Asks the desktop widgets to read widget.json again.
@_cdecl("shuo_widget_reload")
public func shuoWidgetReload() {
    WidgetCenter.shared.reloadAllTimelines()
}

/// The widgets the user has placed, as `{ok, widgets: [{kind, family}]}`. Blocks for up to 3
/// seconds, so it must not be called on the main thread.
@_cdecl("shuo_widget_state")
public func shuoWidgetState() -> UnsafeMutablePointer<CChar>? {
    let done = DispatchSemaphore(value: 0)
    var out: [String: Any] = ["ok": false, "error": "macOS did not answer"]
    WidgetCenter.shared.getCurrentConfigurations { result in
        switch result {
        case .success(let widgets):
            out = ["ok": true, "widgets": widgets.map { ["kind": $0.kind, "family": "\($0.family)"] }]
        case .failure(let error):
            out = ["ok": false, "error": error.localizedDescription]
        }
        done.signal()
    }
    _ = done.wait(timeout: .now() + 3)
    return json(out)
}
