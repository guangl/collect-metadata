import SwiftUI
import AppKit

private enum Source: String, CaseIterable, Identifiable {
    case folder = "本地文件夹", server = "Emby 媒体库"
    var id: Self { self }
}

private struct Entry: Identifiable {
    let id = UUID()
    let title, group: String
    var files: [String] = []
    var remote: Library.Work?
    var status = "待处理"
    var candidates: [Candidate] = []
    var exported: String?
}

private struct Workspace: View {
    @State private var source: Source = .folder
    @State private var local: [Entry] = []
    @State private var remote: [Entry] = []
    @State private var selected: UUID?
    @State private var group = ""
    @State private var filter = ""
    @State private var scanned = ""
    @State private var connected = ""
    @State private var notice = ""
    @State private var busy = false
    @AppStorage("server") private var server = ""
    @AppStorage("outputDirectory") private var output = ""

    private var entries: [Entry] { source == .folder ? local : remote }
    private var visible: [Entry] {
        entries.filter { (group.isEmpty || $0.group == group) &&
            (filter.isEmpty || $0.title.localizedCaseInsensitiveContains(filter)) }
    }
    private var current: Entry? { visible.first { $0.id == selected } }

    var body: some View {
        NavigationSplitView {
            List {
                ForEach(Source.allCases) { item in
                    Button {
                        source = item
                        selected = nil; group = ""; filter = ""; notice = ""
                    } label: {
                        Label(item.rawValue, systemImage: item == .folder ? "folder" : "server.rack")
                    }
                    .buttonStyle(.borderless)
                    .foregroundStyle(item == source ? Color.accentColor : Color.primary)
                }
            }
            .disabled(busy)
            .navigationSplitViewColumnWidth(min: 150, ideal: 170)
        } detail: {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(source.rawValue).font(.title.bold())
                    Spacer()
                    if busy { ProgressView().controlSize(.small) }
                }
                if source == .folder {
                    HStack {
                        Button("选择媒体文件夹…") { scan() }
                        Text(scanned).lineLimit(1).truncationMode(.middle)
                    }
                    HStack {
                        Button("选择输出目录…") { if let dir = pickDirectory() { output = dir } }
                        Text(output.isEmpty ? "请选择 JSON、NFO 和海报的保存位置" : output)
                            .foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    }
                } else {
                    HStack {
                        TextField("Collect Metadata 服务地址", text: $server)
                        Button("读取媒体库") { connect() }
                    }
                    Picker("媒体库", selection: $group) {
                        Text("全部媒体库").tag("")
                        ForEach(Array(Set(remote.map(\.group))).sorted(), id: \.self) { Text($0).tag($0) }
                    }
                }
                HStack {
                    TextField("筛选作品", text: $filter)
                    Text("\(visible.count) 部").monospacedDigit()
                    if source == .folder {
                        Button("刮削当前结果") {
                            let items = visible
                            perform { for item in items { await collect(item, candidate: nil) } }
                        }.disabled(visible.isEmpty || output.isEmpty)
                    }
                }
                Table(visible, selection: $selected) {
                    TableColumn("作品", value: \.title)
                    TableColumn(source == .folder ? "文件" : "媒体库") { row in
                        Text(source == .folder ? "\(row.files.count)" : row.group)
                    }
                    TableColumn("处理结果", value: \.status)
                }
                if let item = current {
                    if !item.candidates.isEmpty {
                        Menu("选择匹配作品（\(item.candidates.count)）") {
                            ForEach(item.candidates, id: \.self) { candidate in
                                Button(candidate.label) { perform { await collect(item, candidate: candidate) } }
                            }
                        }
                    } else {
                        Button(source == .folder ? "刮削所选作品" : "提交所选作品到服务器") {
                            if source == .folder { perform { await collect(item, candidate: nil) } }
                            else { enqueue(item) }
                        }.disabled(source == .folder ? output.isEmpty : server != connected)
                    }
                    if let path = item.exported {
                        Button("在访达中显示结果") { NSWorkspace.shared.open(URL(fileURLWithPath: path)) }
                    }
                }
                if !notice.isEmpty { Text(notice).textSelection(.enabled).foregroundStyle(.secondary) }
            }
            .padding().disabled(busy)
        }.frame(minWidth: 680, minHeight: 420)
    }

    private func pickDirectory() -> String? {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        return panel.runModal() == .OK ? panel.url?.path : nil
    }

    private func perform(_ action: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true; notice = ""
        Task { @MainActor in
            defer { busy = false }
            do { try await action() } catch { notice = error.localizedDescription }
        }
    }

    private func scan() {
        guard let path = pickDirectory() else { return }
        perform {
            let preview = try await callEngine(EngineRequest(action: "scan", folder: path), as: FolderPreview.self)
            local = preview.works.map { Entry(title: $0.query, group: "", files: $0.source_files) }
            scanned = path; selected = nil; filter = ""
            notice = "已识别 \(preview.works.count) 部作品 · \(preview.files) 个文件 · 跳过 \(preview.skipped) 项"
        }
    }

    private func connect() {
        let address = server
        perform {
            let libraries = try await callEngine(EngineRequest(action: "catalog", server: address), as: [Library].self)
            remote = libraries.flatMap { lib in lib.works.map { Entry(title: $0.title, group: lib.name, remote: $0) } }
            connected = address; selected = nil; group = ""; filter = ""
            notice = "已读取 \(libraries.count) 个媒体库"
        }
    }

    private func collect(_ item: Entry, candidate: Candidate?) async {
        guard let i = local.firstIndex(where: { $0.id == item.id }) else { return }
        local[i].status = "刮削中"
        do {
            let result = try await callEngine(EngineRequest(action: "collect", paths: item.files, directory: output, candidate: candidate), as: Outcome.self)
            local[i].status = ["choice":"待选择","success":"已采集","partial":"部分完成","not_found":"未匹配","failed":"失败"][result.stage] ?? result.stage
            local[i].exported = result.output?.directory
            local[i].candidates = result.candidates ?? []
            if let issue = result.output?.message ?? result.message { local[i].status += " · " + issue }
        } catch { local[i].status = error.localizedDescription }
    }

    private func enqueue(_ item: Entry) {
        guard let work = item.remote, let i = remote.firstIndex(where: { $0.id == item.id }) else { return }
        perform {
            let batch = try await callEngine(EngineRequest(action: "enqueue", server: connected, id: work.id, scope: work.kind), as: Int.self)
            remote[i].status = "已提交 #\(batch)"
        }
    }
}

@main struct CollectMetadataNative: App {
    var body: some Scene { WindowGroup("Collect Metadata") { Workspace() } }
}
