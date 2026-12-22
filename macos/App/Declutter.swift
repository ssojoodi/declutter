import SwiftUI
import AppKit

@main
struct Declutter: App {
    var body: some Scene {
        Window("Declutter", id: "main") {
            Explorer()
                .frame(minWidth: 760, minHeight: 560)
        }
        .defaultSize(width: 1020, height: 740)
    }
}

private struct Explorer: View {
    @State private var mode: Mode = .disk
    @State private var folder: URL?
    @State private var reports: [Mode: Report] = [:]
    @State private var path = [0]
    @State private var logical = false
    @State private var busy = false
    @State private var error: String?

    private var current: Int { path.last ?? 0 }
    private var apparent: Bool { mode == .disk && logical }
    private let palette = [Color.indigo, .blue, .teal, .purple, .cyan, .mint]

    var body: some View {
        NavigationSplitView {
            List {
                Section("Explore") {
                    ForEach(Mode.allCases, id: \.self) { option in
                        Button {
                            guard mode != option else { return }
                            mode = option
                            path = [0]
                            error = nil
                            if reports[mode] == nil { load() }
                        } label: {
                            Label(option.rawValue, systemImage: option.symbol)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .listRowBackground(mode == option ? Color.accentColor.opacity(0.18) : Color.clear)
                    }
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 150, ideal: 175, max: 220)
        } detail: {
            VStack(spacing: 0) {
                if busy {
                    ProgressView(mode == .disk ? "Scanning folder…" : "Sampling processes…")
                } else if let error {
                    Text(error).foregroundStyle(.secondary)
                    Button("Try again") { load() }.padding(.top)
                } else if let report = reports[mode] {
                    contents(report)
                } else {
                    Image(systemName: "folder").font(.system(size: 48)).foregroundStyle(.tint)
                    Text("Explore disk space").font(.title.bold()).padding(.top)
                    Text("Choose a folder to see its largest files and subfolders.")
                        .foregroundStyle(.secondary).padding(.vertical, 8)
                    Button("Choose Folder…", action: choose).buttonStyle(.borderedProminent)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .navigationTitle(mode.rawValue)
            .toolbar {
                ToolbarItemGroup {
                    Button { path.removeLast() } label: { Label("Back", systemImage: "chevron.left") }
                        .disabled(path.count < 2 || busy).keyboardShortcut("[")
                    if mode == .disk {
                        Button("Choose Folder…", action: choose).keyboardShortcut("o")
                        Picker("Size", selection: $logical) {
                            Text("Allocated").tag(false)
                            Text("Logical").tag(true)
                        }.pickerStyle(.segmented).labelsHidden().fixedSize()
                    }
                    Button { load() } label: { Label("Refresh", systemImage: "arrow.clockwise") }
                        .disabled(busy || (mode == .disk && folder == nil)).keyboardShortcut("r")
                }
            }
        }
        .disabled(busy)
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = "Scan"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        folder = url
        load()
    }

    private func load() {
        guard !busy else { return }
        let selected = mode
        let url = folder
        let seconds = reports[mode] == nil ? 5 : 3
        busy = true
        error = nil
        path = [0]
        Task { @MainActor in
            let result = await Task.detached(priority: .userInitiated) { () -> Report? in
                if selected == .disk { return url.flatMap(scan) }
                return sample(selected, seconds: seconds)
            }.value
            reports[selected] = result
            if result == nil {
                error = selected == .disk ? "Couldn’t read this folder. Check its permissions." : "No readable processes found."
            }
            busy = false
        }
    }

    private func breadcrumbs(_ report: Report) -> some View {
        let ancestors = path.indices.dropLast()
        let name = report.items[current].name
        func link(_ depth: Int) -> some View {
            let title = report.items[path[depth]].name
            return Button(title) { path = Array(path.prefix(depth + 1)) }
                .help("Go to \(title)")
        }

        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                ForEach(ancestors, id: \.self) { depth in
                    link(depth).buttonStyle(.link)
                    Image(systemName: "chevron.right")
                        .font(.caption).foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                }
                Text(name).font(.headline)
            }
            .fixedSize(horizontal: true, vertical: false)

            HStack(spacing: 8) {
                if !ancestors.isEmpty {
                    Menu {
                        ForEach(ancestors, id: \.self) { depth in
                            link(depth)
                        }
                    } label: {
                        Label("Go to ancestor", systemImage: "ellipsis.circle")
                            .labelStyle(.iconOnly)
                    }
                    .fixedSize()
                }
                Text(name).font(.headline).truncationMode(.middle).help(name)
            }
        }
        .lineLimit(1)
    }

    private func contents(_ report: Report) -> some View {
        let node = report.items[current]
        let ids = report.ranked(current, logical: apparent)
        let colors = Dictionary(uniqueKeysWithValues: ids.prefix(12).enumerated().map { ($1, palette[$0 % palette.count]) })
        return VStack(alignment: .leading, spacing: 14) {
            breadcrumbs(report)
            HStack(alignment: .firstTextBaseline) {
                Text(report.unit.text(node.size(apparent))).font(.largeTitle.bold()).monospacedDigit()
                Text(caption(report)).foregroundStyle(.secondary)
            }
            if ids.isEmpty {
                Text("No readable items in this folder.").foregroundStyle(.secondary)
                Spacer()
            } else {
                if node.size(apparent) > 0 {
                    Text("Largest items · Top \(min(ids.count, 12))").font(.subheadline.bold())
                    GeometryReader { geo in
                        let layout = tiles(ids, in: geo.size) { report.items[$0].size(apparent) }
                        ZStack(alignment: .topLeading) {
                            ForEach(layout) { tile in
                                block(tile, report, colors[tile.id] ?? .blue)
                            }
                        }
                    }.frame(minHeight: 130, maxHeight: 260)
                }
                Divider()
                HStack {
                    Text("\(ids.count) items")
                    Spacer()
                    if mode == .disk { Text(logical ? "Allocated" : "Logical").frame(width: 100, alignment: .trailing) }
                    Text(column(report)).frame(width: 100, alignment: .trailing)
                    Color.clear.frame(width: 16, height: 1)
                }.font(.caption.bold()).foregroundStyle(.secondary)
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(ids, id: \.self) { id in
                            row(id, report, colors[id] ?? .secondary)
                        }
                    }
                }.frame(minHeight: 120).id(path)
            }
        }.padding(24)
    }

    private func column(_ report: Report) -> String {
        if mode == .disk { return logical ? "Logical" : "Allocated" }
        return mode == .memory ? "Avg. RSS" : (report.unit == .watts ? "Avg. power" : "CPU share")
    }

    private func caption(_ report: Report) -> String {
        if mode == .disk { return logical ? "Logical size" : "Allocated on disk" }
        if mode == .memory { return "Average resident memory · shared pages may overlap" }
        return report.unit == .watts ? "Estimated process power" : "CPU share · energy readings unavailable"
    }

    private func open(_ id: Int, _ report: Report) {
        let item = report.items[id]
        if item.folder || !item.children.isEmpty {
            path.append(id)
        } else if mode == .disk, let folder {
            let url = (path.dropFirst() + [id]).reduce(folder) { $0.appendingPathComponent(report.items[$1].name) }
            NSWorkspace.shared.activateFileViewerSelecting([url])
        }
    }

    private func row(_ id: Int, _ report: Report, _ color: Color) -> some View {
        let item = report.items[id]
        let branch = item.folder || !item.children.isEmpty
        return Button { open(id, report) } label: {
            HStack {
                Image(systemName: mode == .disk ? (branch ? "folder.fill" : "doc.fill") : mode.symbol)
                    .foregroundStyle(color).frame(width: 18)
                Text(item.name).lineLimit(1).truncationMode(.middle)
                Text(item.detail).font(.caption).foregroundStyle(.secondary)
                Spacer()
                if mode == .disk {
                    Text(report.unit.text(item.size(!logical))).foregroundStyle(.secondary)
                        .frame(width: 100, alignment: .trailing)
                }
                Text(report.unit.text(item.size(apparent))).fontWeight(.medium)
                    .frame(width: 100, alignment: .trailing)
                Image(systemName: branch ? "chevron.right" : "arrow.up.forward.square")
                    .opacity(branch || mode == .disk ? 1 : 0).frame(width: 16)
            }.monospacedDigit().padding(.vertical, 7).contentShape(Rectangle())
        }.buttonStyle(.plain).disabled(!branch && mode != .disk)
    }

    private func block(_ tile: Tile, _ report: Report, _ color: Color) -> some View {
        let rect = tile.frame
        let item = report.items[tile.id]
        let value = report.unit.text(item.size(apparent))
        return Button { open(tile.id, report) } label: {
            RoundedRectangle(cornerRadius: 8).fill(color.gradient)
                .overlay(alignment: .bottomLeading) {
                    if rect.width > 72 && rect.height > 35 {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(item.name).font(.headline)
                            if rect.height > 54 { Text(value).font(.caption) }
                        }.lineLimit(1).foregroundStyle(.white).shadow(radius: 3).padding(9)
                    }
                }.padding(2)
        }
        .buttonStyle(.plain)
        .frame(width: rect.width, height: rect.height).clipped()
        .position(x: rect.midX, y: rect.midY)
        .help("\(item.name) · \(value)")
        .accessibilityLabel("\(item.name), \(value)")
    }
}
