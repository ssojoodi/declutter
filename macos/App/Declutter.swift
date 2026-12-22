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
    @State private var panelState = InspectorState()
    @State private var pendingReveal: URL?
    @State private var hovered: Int?
    @State private var hintID: Int?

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
                            panelState.clearSelection()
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
                    VStack(spacing: 12) {
                        Button(action: choose) {
                            Image(systemName: "folder.badge.plus")
                                .font(.system(size: 36, weight: .medium))
                                .frame(width: 76, height: 76)
                                .foregroundStyle(.tint)
                                .background(Color.accentColor.opacity(0.1), in: RoundedRectangle(cornerRadius: 20))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Choose Folder")
                        .help("Choose Folder (⌘O)")
                        Text("Explore disk space").font(.title2.weight(.semibold))
                        Text("Click the folder or press ⌘O to start a scan.")
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .navigationTitle(mode.rawValue)
            .toolbar {
                ToolbarItemGroup {
                    Button { path.removeLast() } label: { Label("Back", systemImage: "chevron.left") }
                        .help("Back")
                        .disabled(path.count < 2 || busy).keyboardShortcut("[")
                    if mode == .disk {
                        Button(action: choose) {
                            Label("Choose Folder…", systemImage: "folder")
                        }
                        .labelStyle(.iconOnly)
                        .help("Choose Folder (⌘O)")
                        .keyboardShortcut("o")
                        Menu {
                            Picker("Disk size", selection: $logical) {
                                Text("Allocated on disk").tag(false)
                                Text("Logical size").tag(true)
                            }.pickerStyle(.inline)
                        } label: {
                            Label("Disk Settings", systemImage: "slider.horizontal.3")
                        }
                        .labelStyle(.iconOnly)
                        .menuIndicator(.hidden)
                        .help("Disk Settings · Allocated or logical size")
                    }
                    Button { load() } label: { Label("Refresh", systemImage: "arrow.clockwise") }
                        .help("Refresh")
                        .disabled(busy || (mode == .disk && folder == nil)).keyboardShortcut("r")
                    Button {
                        panelState.visible.toggle()
                    } label: {
                        Label(panelState.visible ? "Hide Inspector" : "Show Inspector", systemImage: "sidebar.right")
                    }
                    .help(panelState.visible ? "Hide Inspector" : "Show Inspector")
                    .keyboardShortcut("i", modifiers: [.command, .option])
                    .disabled(reports[mode] == nil || busy)
                }
            }
        }
        .disabled(busy)
        .onChange(of: path) { _, _ in
            panelState.clearSelection()
            clearHover()
        }
        .alert("Show file in Finder?", isPresented: Binding(
            get: { pendingReveal != nil },
            set: { if !$0 { pendingReveal = nil } }
        ), presenting: pendingReveal) { url in
            Button("Cancel", role: .cancel) {}
            Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([url]) }
        } message: { url in
            Text("Finder will select “\(url.lastPathComponent)” without opening it.")
        }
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
        panelState.clearSelection()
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
                Text(report.unit.text(node.size(apparent)))
                    .font(.system(.largeTitle, design: .rounded, weight: .semibold))
                    .monospacedDigit().fixedSize()
                Text(caption(report)).font(.subheadline).foregroundStyle(.secondary)
            }
            if ids.isEmpty {
                Text("No readable items in this folder.").foregroundStyle(.secondary)
                Spacer()
            } else {
                if node.size(apparent) > 0 {
                    if ids.count > 12 {
                        Text("Showing the largest 12 of \(ids.count) items")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    GeometryReader { geo in
                        let layout = tiles(ids, in: geo.size) { report.items[$0].size(apparent) }
                        ZStack(alignment: .topLeading) {
                            ForEach(layout) { tile in
                                block(tile, report, colors[tile.id] ?? .blue)
                            }
                            if let id = hintID, id == hovered, let tile = layout.first(where: { $0.id == id }) {
                                tooltip(tile, report, geo.size)
                            }
                        }
                        .task(id: hovered) {
                            guard let id = hovered else { return }
                            do { try await Task.sleep(for: .seconds(2)) } catch { return }
                            if hovered == id { hintID = id }
                        }
                        .onDisappear { clearHover() }
                    }.id(path).frame(minHeight: 130)
                } else {
                    Text("No measurable usage. Open the inspector to browse all items.")
                        .foregroundStyle(.secondary)
                    Spacer()
                }
            }
        }
        .padding(20)
        .inspector(isPresented: $panelState.visible) {
            inspector(report, ids: ids, colors: colors)
                .inspectorColumnWidth(min: 240, ideal: 290, max: 420)
        }
    }

    private func inspector(_ report: Report, ids: [Int], colors: [Int: Color]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if let id = panelState.selection, ids.contains(id) {
                Button { panelState.clearSelection() } label: {
                    Label("All items (\(ids.count))", systemImage: "chevron.left")
                }
                .buttonStyle(.link).padding(16)
                Divider()
                ScrollView { details(id, report, colors[id] ?? .secondary) }
                    .id(id)
            } else {
                HStack {
                    Text("\(ids.count) items").font(.headline)
                    Spacer()
                    Text(column(report)).font(.caption).foregroundStyle(.secondary)
                }.padding(16)
                Divider()
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(ids, id: \.self) { id in
                            row(id, report, colors[id] ?? .secondary)
                            Divider()
                        }
                    }.padding(.horizontal, 14)
                }.id(path)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func details(_ id: Int, _ report: Report, _ color: Color) -> some View {
        let item = report.items[id]
        let total = report.items[current].size(apparent)
        let size = item.size(apparent)
        return VStack(alignment: .leading, spacing: 14) {
            Image(systemName: mode == .disk ? "doc.fill" : mode.symbol)
                .font(.largeTitle).foregroundStyle(color)
            Text(item.name).font(.title3.bold()).textSelection(.enabled)
            if !item.detail.isEmpty {
                Text(item.detail).font(.subheadline).foregroundStyle(.secondary)
            }
            Divider()
            if mode == .disk {
                LabeledContent("Allocated", value: report.unit.text(item.amount))
                LabeledContent("Logical", value: report.unit.text(item.logical))
            } else {
                LabeledContent(column(report), value: report.unit.text(size))
            }
            if total > 0 && size <= total {
                let share = size / total
                LabeledContent("Share of total", value: share.formatted(.percent.precision(.fractionLength(1))))
                ProgressView(value: share).tint(color)
            }
            if mode == .disk {
                Divider()
                Button {
                    guard let folder else { return }
                    pendingReveal = (path.dropFirst() + [id]).reduce(folder) {
                        $0.appendingPathComponent(report.items[$1].name)
                    }
                } label: {
                    Label("Show in Finder…", systemImage: "arrow.up.forward.square")
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(16)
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

    private func clearHover() {
        hovered = nil
        hintID = nil
    }

    private func tooltip(_ tile: Tile, _ report: Report, _ size: CGSize) -> some View {
        let item = report.items[tile.id]
        let width = min(300, size.width)
        let x = min(max(tile.frame.midX, width / 2), size.width - width / 2)
        let y = tile.frame.midY < size.height / 2 ? size.height - 36 : 36
        return VStack(alignment: .leading, spacing: 3) {
            Text("\(item.name) · \(report.unit.text(item.size(apparent)))")
                .font(.callout.bold()).lineLimit(1).truncationMode(.middle)
            Text(item.action.hint).font(.caption)
        }
        .padding(10)
        .frame(width: width, alignment: .leading)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 9))
        .shadow(color: .black.opacity(0.18), radius: 6, y: 2)
        .position(x: x, y: y)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func open(_ id: Int, _ report: Report) {
        clearHover()
        switch report.items[id].action {
        case .explore:
            path.append(id)
        case .inspect:
            panelState.inspect(id)
        }
    }

    private func row(_ id: Int, _ report: Report, _ color: Color) -> some View {
        let item = report.items[id]
        let branch = item.action == .explore
        return Button { open(id, report) } label: {
            HStack(spacing: 8) {
                Image(systemName: mode == .disk ? (branch ? "folder.fill" : "doc.fill") : mode.symbol)
                    .foregroundStyle(color).frame(width: 16)
                VStack(alignment: .leading, spacing: 3) {
                    Text(item.name).lineLimit(1).truncationMode(.middle)
                    if !item.detail.isEmpty {
                        Text(item.detail).font(.caption).foregroundStyle(.secondary)
                    }
                }
                Spacer(minLength: 0)
                Text(report.unit.text(item.size(apparent))).monospacedDigit().fixedSize()
                Image(systemName: branch ? "chevron.right" : "info.circle")
                    .font(.caption).foregroundStyle(.secondary).frame(width: 12)
            }.padding(.vertical, 11).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("\(item.name) · \(item.action.hint)")
    }

    private func block(_ tile: Tile, _ report: Report, _ color: Color) -> some View {
        let rect = tile.frame
        let item = report.items[tile.id]
        let value = report.unit.text(item.size(apparent))
        let action = item.action
        let icon = mode == .disk ? (item.folder ? "folder.fill" : "doc.fill") : mode.symbol
        let label = rect.width >= 84 && rect.height >= 36
        let showIcon = min(rect.width, rect.height) >= 24
        return Button { open(tile.id, report) } label: {
            RoundedRectangle(cornerRadius: 8).fill(color.gradient)
                .overlay(alignment: label ? .bottomLeading : .center) {
                    HStack(spacing: 6) {
                        if showIcon { Image(systemName: icon).font(.caption.bold()) }
                        if label {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(item.name).font(.headline)
                                if rect.height > 54 { Text(value).font(.caption) }
                            }.lineLimit(1)
                            if rect.width > 132 {
                                Spacer(minLength: 0)
                                Image(systemName: action == .explore ? "chevron.right" : "info.circle")
                                    .font(.caption.bold())
                            }
                        }
                    }
                    .foregroundStyle(.white).shadow(color: .black.opacity(0.5), radius: 2)
                    .padding(label ? 8 : 0)
                }
                .overlay {
                    if hovered == tile.id || (panelState.visible && panelState.selection == tile.id) {
                        RoundedRectangle(cornerRadius: 8).strokeBorder(.white.opacity(0.8), lineWidth: 2)
                    }
                }.padding(2)
        }
        .buttonStyle(.plain)
        .frame(width: rect.width, height: rect.height).clipped()
        .contentShape(Rectangle())
        .onHover { inside in
            if inside {
                hintID = nil
                hovered = tile.id
            } else if hovered == tile.id {
                clearHover()
            }
        }
        .accessibilityLabel("\(item.name), \(value)")
        .accessibilityHint(Text(action.hint))
        .position(x: rect.midX, y: rect.midY)
    }
}
