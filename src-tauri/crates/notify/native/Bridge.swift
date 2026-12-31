// The macOS half of the notifications: UserNotifications, behind C symbols. build.rs compiles
// this into a static library and src/macos.rs calls it. Every function here may wait for the
// system, so none is to be called on the main thread, except shuo_notify_listen.
import Foundation
import UserNotifications

public typealias ShuoPressCallback = @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>) -> Void

/// What shuo_notify_permission and shuo_notify_ask answer.
private enum Permission: Int32 {
    case allowed = 0
    case denied = 1
    case notAsked = 2
    case unavailable = 3
}

/// UNUserNotificationCenter raises an exception in a program that is not an app bundle, which is
/// what `cargo run`, `cargo test` and `tauri dev` start.
private var bundled: Bool {
    Bundle.main.bundleIdentifier != nil && Bundle.main.bundleURL.pathExtension == "app"
}

/// Runs something that answers through a completion handler and waits for the answer.
private func waiting<T>(seconds: Double, fallback: T, _ ask: (@escaping (T) -> Void) -> Void) -> T {
    let done = DispatchSemaphore(value: 0)
    let lock = NSLock()
    var answer = fallback
    ask { value in
        lock.lock()
        answer = value
        lock.unlock()
        done.signal()
    }
    _ = done.wait(timeout: .now() + seconds)
    lock.lock()
    defer { lock.unlock() }
    return answer
}

// MARK: Presses

private final class Delegate: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Delegate()
    var callback: ShuoPressCallback?

    /// A notification is shown while the app is in front, too.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }

    /// A click on the notification itself is reported as "open", one on a button as the button's
    /// action. Closing a notification is not reported.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let action: String?
        switch response.actionIdentifier {
        case UNNotificationDefaultActionIdentifier: action = "open"
        case UNNotificationDismissActionIdentifier: action = nil
        default: action = response.actionIdentifier
        }
        if let action {
            response.notification.request.identifier.withCString { tag in
                action.withCString { name in callback?(tag, name) }
            }
        }
        completionHandler()
    }
}

/// Has presses reported to `callback`. The press that started the app is only reported if this
/// runs before the app has finished launching.
@_cdecl("shuo_notify_listen")
public func shuoNotifyListen(_ callback: ShuoPressCallback) {
    guard bundled else { return }
    Delegate.shared.callback = callback
    UNUserNotificationCenter.current().delegate = Delegate.shared
}

// MARK: Permission

private func permission() -> Permission {
    waiting(seconds: 5, fallback: .unavailable) { answer in
        UNUserNotificationCenter.current().getNotificationSettings { settings in
            switch settings.authorizationStatus {
            case .authorized, .provisional: answer(.allowed)
            case .denied: answer(.denied)
            case .notDetermined: answer(.notAsked)
            @unknown default: answer(.unavailable)
            }
        }
    }
}

@_cdecl("shuo_notify_permission")
public func shuoNotifyPermission() -> Int32 {
    guard bundled else { return Permission.unavailable.rawValue }
    return permission().rawValue
}

/// Has macOS ask the user, which it does once only, and waits for the answer: up to five minutes,
/// after which the question is still on screen and the answer is taken to be "not yet".
private func ask() -> Permission {
    let current = permission()
    guard current == .notAsked else { return current }
    return waiting(seconds: 300, fallback: .notAsked) { answer in
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
            answer(granted ? .allowed : .denied)
        }
    }
}

@_cdecl("shuo_notify_ask")
public func shuoNotifyAsk() -> Int32 {
    guard bundled else { return Permission.unavailable.rawValue }
    return ask().rawValue
}

// MARK: Showing

private struct Post: Decodable {
    struct Button: Decodable {
        let action: String
        let label: String
    }

    let tag: String
    /// Notifications of one thread are grouped in the notification center.
    let thread: String?
    let title: String
    let subtitle: String?
    let body: String
    let image: String?
    let buttons: [Button]
}

/// macOS takes a notification's buttons from a category registered beforehand, so every set of
/// buttons is a category of its own, named after what is in it.
private func categoryName(_ buttons: [Post.Button]) -> String {
    var hash: UInt64 = 0xcbf2_9ce4_8422_2325
    for byte in buttons.map({ "\($0.action)\u{1f}\($0.label)" }).joined(separator: "\u{1e}").utf8 {
        hash = (hash ^ UInt64(byte)) &* 0x0000_0100_0000_01b3
    }
    return "buttons." + String(hash, radix: 16)
}

/// Registers the category for a set of buttons, and drops the ones no notification uses any
/// more: the labels are the publishers', so there is no end to the sets that can come.
private func register(_ buttons: [Post.Button]) -> String {
    let center = UNUserNotificationCenter.current()
    let name = categoryName(buttons)
    let shown = waiting(seconds: 5, fallback: [UNNotification]()) { answer in
        center.getDeliveredNotifications { answer($0) }
    }
    let registered = waiting(seconds: 5, fallback: Set<UNNotificationCategory>()) { answer in
        center.getNotificationCategories { answer($0) }
    }
    let used = Set(shown.map { $0.request.content.categoryIdentifier })
    var kept = registered.filter { used.contains($0.identifier) && $0.identifier != name }
    kept.insert(
        UNNotificationCategory(
            identifier: name,
            actions: buttons.map { UNNotificationAction(identifier: $0.action, title: $0.label, options: []) },
            intentIdentifiers: [],
            options: []
        )
    )
    center.setNotificationCategories(kept)
    return name
}

/// A copy of the picture for the system to keep: it moves an attached file away.
private func attachment(_ path: String) -> UNNotificationAttachment? {
    let source = URL(fileURLWithPath: path)
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ntfy-shuo-notifications")
    let copy = folder.appendingPathComponent("\(UUID().uuidString).\(source.pathExtension.lowercased())")
    do {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try FileManager.default.copyItem(at: source, to: copy)
        return try UNNotificationAttachment(identifier: "image", url: copy, options: nil)
    } catch {
        try? FileManager.default.removeItem(at: copy)
        NSLog("Ntfy Shuo: a notification's picture was left out: %@", error.localizedDescription)
        return nil
    }
}

/// Shows a notification, in place of the one with the same tag. Returns nothing when it is
/// shown, "denied" when the user does not allow notifications, and otherwise what went wrong, as
/// a string the caller frees with shuo_notify_free.
@_cdecl("shuo_notify_post")
public func shuoNotifyPost(_ payload: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
    guard bundled else { return strdup("unavailable") }
    guard let post = try? JSONDecoder().decode(Post.self, from: Data(String(cString: payload).utf8)) else {
        return strdup("the notification could not be read")
    }
    switch ask() {
    case .allowed: break
    case .denied, .notAsked: return strdup("denied")
    case .unavailable: return strdup("unavailable")
    }
    let content = UNMutableNotificationContent()
    content.title = post.title
    if let subtitle = post.subtitle { content.subtitle = subtitle }
    content.body = post.body
    content.sound = .default
    if let thread = post.thread { content.threadIdentifier = thread }
    if !post.buttons.isEmpty { content.categoryIdentifier = register(post.buttons) }
    // A picture that cannot be attached is no reason to keep the notification back.
    if let image = post.image, let attached = attachment(image) { content.attachments = [attached] }
    let request = UNNotificationRequest(identifier: post.tag, content: content, trigger: nil)
    let failure = waiting(seconds: 10, fallback: "macOS did not answer" as String?) { answer in
        UNUserNotificationCenter.current().add(request) { error in
            answer(error.map { "\($0.localizedDescription) (\(($0 as NSError).domain) \(($0 as NSError).code))" })
        }
    }
    return failure.flatMap { strdup($0) }
}

@_cdecl("shuo_notify_free")
public func shuoNotifyFree(_ text: UnsafeMutablePointer<CChar>?) {
    free(text)
}

// MARK: Taking away

private struct Withdrawal: Decodable {
    let tags: [String]?
    let thread: String?
}

/// Takes notifications away, by their tags or all of a thread.
@_cdecl("shuo_notify_withdraw")
public func shuoNotifyWithdraw(_ payload: UnsafePointer<CChar>) {
    guard bundled else { return }
    guard let withdrawal = try? JSONDecoder().decode(Withdrawal.self, from: Data(String(cString: payload).utf8)) else {
        return
    }
    let center = UNUserNotificationCenter.current()
    var tags = withdrawal.tags ?? []
    if let thread = withdrawal.thread {
        let shown = waiting(seconds: 5, fallback: [UNNotification]()) { answer in
            center.getDeliveredNotifications { answer($0) }
        }
        tags += shown.filter { $0.request.content.threadIdentifier == thread }.map { $0.request.identifier }
    }
    guard !tags.isEmpty else { return }
    center.removeDeliveredNotifications(withIdentifiers: tags)
    center.removePendingNotificationRequests(withIdentifiers: tags)
}
