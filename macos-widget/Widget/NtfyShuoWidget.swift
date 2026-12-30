import AppIntents
import Darwin
import SwiftUI
import WidgetKit

// The desktop widget. The app writes widget.json into its own data folder and asks for a redraw;
// this extension only reads that file and draws it.

struct Message: Codable, Identifiable {
    var id: String
    var title: String
    var topic: String
    var priority: Int
    /// ms
    var time: Double
}

struct Snapshot: Codable {
    /// ms
    var updatedAt: Double
    var unread: Int
    var messages: [Message]
}

/// widget.json in the app's data folder. The widget's bundle ID is the app's plus `.widget`, and
/// its sandbox may read only that folder (Widget.entitlements). App Groups would be the usual way,
/// but they need a Team ID, which a self-signed app does not have.
func loadSnapshot() -> Snapshot? {
    guard let id = Bundle.main.bundleIdentifier, id.hasSuffix(".widget"), let pw = getpwuid(getuid()) else {
        return nil
    }
    let app = String(id.dropLast(".widget".count))
    let url = URL(fileURLWithPath: String(cString: pw.pointee.pw_dir))
        .appendingPathComponent("Library/Application Support/\(app)/widget.json")
    guard let data = try? Data(contentsOf: url) else { return nil }
    return try? JSONDecoder().decode(Snapshot.self, from: data)
}

func sampleSnapshot() -> Snapshot {
    let now = Date().timeIntervalSince1970 * 1000
    return Snapshot(updatedAt: now, unread: 3, messages: [
        Message(id: "s3", title: "資料庫連線數超過上限", topic: "系統告警", priority: 5, time: now),
        Message(id: "s2", title: "每日弱點掃描：3 項高風險", topic: "弱點掃描", priority: 4, time: now - 3_600_000),
        Message(id: "s1", title: "新的使用者回饋", topic: "使用者回饋", priority: 3, time: now - 86_400_000),
    ])
}

// MARK: Right-click "Edit Widget"

enum MinimumPriority: String, AppEnum {
    case all
    case high
    case urgent

    static var typeDisplayRepresentation: TypeDisplayRepresentation = "最低優先級"
    static var caseDisplayRepresentations: [MinimumPriority: DisplayRepresentation] = [
        .all: "全部",
        .high: "優先級 4 以上",
        .urgent: "只有優先級 5",
    ]

    var threshold: Int {
        switch self {
        case .all: return 1
        case .high: return 4
        case .urgent: return 5
        }
    }
}

struct LatestConfiguration: WidgetConfigurationIntent {
    static var title: LocalizedStringResource = "最新訊息"
    static var description = IntentDescription("選擇要顯示哪些優先級的訊息。")

    @Parameter(title: "最低優先級", default: .all)
    var minimum: MinimumPriority
}

// MARK: Timeline

struct LatestEntry: TimelineEntry {
    let date: Date
    let snapshot: Snapshot?
    let threshold: Int

    var messages: [Message] { (snapshot?.messages ?? []).filter { $0.priority >= threshold } }
}

struct LatestProvider: AppIntentTimelineProvider {
    func placeholder(in context: Context) -> LatestEntry {
        LatestEntry(date: .now, snapshot: sampleSnapshot(), threshold: 1)
    }

    func snapshot(for configuration: LatestConfiguration, in context: Context) async -> LatestEntry {
        LatestEntry(
            date: .now, snapshot: loadSnapshot() ?? (context.isPreview ? sampleSnapshot() : nil),
            threshold: configuration.minimum.threshold)
    }

    /// The app asks for a redraw whenever the data changes; this refresh only updates the times.
    func timeline(for configuration: LatestConfiguration, in context: Context) async -> Timeline<LatestEntry> {
        let entry = LatestEntry(date: .now, snapshot: loadSnapshot(), threshold: configuration.minimum.threshold)
        return Timeline(entries: [entry], policy: .after(.now.addingTimeInterval(15 * 60)))
    }
}

// MARK: Views

func appLink(_ path: String) -> URL {
    URL(string: "ntfyshuo://\(path)")!
}

func clock(_ ms: Double) -> String {
    let date = Date(timeIntervalSince1970: ms / 1000)
    let format = DateFormatter()
    format.dateFormat = Calendar.current.isDateInToday(date) ? "HH:mm" : "M/d"
    return format.string(from: date)
}

struct PriorityBadge: View {
    let priority: Int

    var color: Color {
        switch priority {
        case 5: return .red
        case 4: return .orange
        default: return .secondary
        }
    }

    var body: some View {
        Text("\(priority)")
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(color)
            .frame(width: 18, height: 18)
            .background(color.opacity(0.15), in: RoundedRectangle(cornerRadius: 5))
    }
}

struct MessageRow: View {
    let message: Message

    var body: some View {
        HStack(spacing: 8) {
            PriorityBadge(priority: message.priority)
            Text(message.title)
                .font(.system(size: 13, weight: message.priority >= 4 ? .semibold : .regular))
                .lineLimit(1)
            Spacer(minLength: 4)
            Text(clock(message.time))
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
        }
    }
}

struct LatestView: View {
    @Environment(\.widgetFamily) var family
    let entry: LatestEntry

    var body: some View {
        if let snapshot = entry.snapshot {
            if family == .systemSmall {
                small(snapshot)
            } else {
                medium(snapshot)
            }
        } else {
            VStack(spacing: 6) {
                Image(systemName: "bell")
                    .font(.system(size: 22))
                    .foregroundStyle(.secondary)
                Text("開啟 Ntfy Shuo 後顯示")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
        }
    }

    func small(_ snapshot: Snapshot) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("未讀")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
            Text("\(snapshot.unread)")
                .font(.system(size: 34, weight: .semibold))
            Spacer(minLength: 0)
            if let first = entry.messages.first {
                Text(first.title)
                    .font(.system(size: 12))
                    .lineLimit(2)
            }
            Text("\(clock(snapshot.updatedAt)) 更新")
                .font(.system(size: 10))
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    func medium(_ snapshot: Snapshot) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Text("最新訊息 · 未讀 \(snapshot.unread)")
                Spacer()
                Text("\(clock(snapshot.updatedAt)) 更新")
            }
            .font(.system(size: 11))
            .foregroundStyle(.secondary)
            if entry.messages.isEmpty {
                Text("沒有符合的訊息")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            ForEach(entry.messages.prefix(3)) { message in
                Link(destination: appLink("message/\(message.id)")) {
                    MessageRow(message: message)
                }
            }
            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

struct LatestWidget: Widget {
    var body: some WidgetConfiguration {
        AppIntentConfiguration(kind: "Latest", intent: LatestConfiguration.self, provider: LatestProvider()) { entry in
            LatestView(entry: entry)
                .widgetURL(appLink("inbox"))
                .containerBackground(for: .widget) { Color(nsColor: .controlBackgroundColor) }
        }
        .configurationDisplayName("最新訊息")
        .description("最近收到的 ntfy 訊息和未讀數。")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

@main
struct NtfyShuoWidgetBundle: WidgetBundle {
    var body: some Widget {
        LatestWidget()
    }
}
