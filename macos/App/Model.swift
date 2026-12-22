import Foundation

enum Mode: String, CaseIterable {
    case disk = "Disk", memory = "Memory", power = "Power"
    var symbol: String {
        switch self {
        case .disk: return "internaldrive"
        case .memory: return "memorychip"
        case .power: return "bolt"
        }
    }
}

enum UnitKind {
    case bytes, watts, share
    func text(_ value: Double) -> String {
        switch self {
        case .bytes:
            return ByteCountFormatter.string(fromByteCount: Int64(min(value, 9e18)), countStyle: .file)
        case .watts: return String(format: "%.3f W", value)
        case .share: return String(format: "%.1f%%", value)
        }
    }
}

struct InspectorState {
    var visible = false
    private(set) var selection: Int?

    mutating func inspect(_ id: Int) {
        selection = id
        visible = true
    }

    mutating func clearSelection() {
        selection = nil
    }
}

enum ItemAction {
    case explore, inspect

    var hint: String {
        switch self {
        case .explore: return "Click to explore inside"
        case .inspect: return "Click to view details in the inspector"
        }
    }
}

struct Item {
    let name: String
    var amount: Double
    var logical: Double = 0
    var detail = ""
    var children: [Int] = []
    var folder = false
    var action: ItemAction {
        folder || !children.isEmpty ? .explore : .inspect
    }
    func size(_ apparent: Bool) -> Double { apparent ? logical : amount }
}

struct Report {
    var items: [Item] = []
    var unit: UnitKind = .bytes
    func ranked(_ id: Int, logical: Bool) -> [Int] {
        items[id].children.sorted { items[$0].size(logical) > items[$1].size(logical) }
    }
}

private final class DiskBuilder { var report = Report() }

func scan(_ url: URL) -> Report? {
    let builder = DiskBuilder()
    let success = withExtendedLifetime(builder) {
        dc_scan(url.path, Unmanaged.passUnretained(builder).toOpaque()) {
            context, parent, bytes, count, folder, allocated, logical, sparse in
            let builder = Unmanaged<DiskBuilder>.fromOpaque(context!).takeUnretainedValue()
            let name = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
            let index = builder.report.items.count
            builder.report.items.append(Item(name: name, amount: Double(allocated), logical: Double(logical),
                                             detail: sparse ? "Sparse" : "", folder: folder))
            if index > 0 { builder.report.items[Int(parent)].children.append(index) }
            return UInt(index)
        }
    }
    return success ? builder.report : nil
}

struct Reading {
    let pid: Int32
    let parent: Int32
    let name: String
    let start: UInt64
    let rss: UInt64
    let cpu: UInt64
    let energy: UInt64
}

private final class Snapshot { var rows: [Reading] = [] }

func snapshot() -> [Reading] {
    let result = Snapshot()
    dc_processes(Unmanaged.passUnretained(result).toOpaque()) {
        context, pid, parent, name, start, rss, cpu, energy in
        Unmanaged<Snapshot>.fromOpaque(context!).takeUnretainedValue().rows.append(
            Reading(pid: pid, parent: parent, name: String(cString: name!), start: start,
                    rss: rss, cpu: cpu, energy: energy))
    }
    return result.rows
}

struct Samples {
    private var first: [Int32: Reading] = [:]
    private var last: [Int32: Reading] = [:]
    private var memory: [Int32: Double] = [:]
    private var intervals = 0

    mutating func add(_ rows: [Reading]) {
        // Trapezoidal RSS average. Missing processes contribute zero.
        if !last.isEmpty || !first.isEmpty {
            intervals += 1
            for row in last.values { memory[row.pid, default: 0] += Double(row.rss) / 2 }
            for row in rows { memory[row.pid, default: 0] += Double(row.rss) / 2 }
        }
        last.removeAll(keepingCapacity: true)
        for row in rows {
            if first[row.pid]?.start != row.start {
                first[row.pid] = row
                memory[row.pid] = intervals == 0 ? 0 : Double(row.rss) / 2
            }
            last[row.pid] = row
        }
    }

    func report(_ mode: Mode, seconds: Double) -> Report? {
        guard intervals > 0, !last.isEmpty, seconds > 0 else { return nil }
        let rows = last.values.sorted { $0.pid < $1.pid }
        func delta(_ row: Reading, _ key: KeyPath<Reading, UInt64>) -> Double {
            let end = row[keyPath: key]
            let start = first[row.pid]![keyPath: key]
            return Double(end - min(start, end))
        }
        let watts = rows.contains { delta($0, \.energy) > 0 }
        let cpu = rows.reduce(0.0) { $0 + delta($1, \.cpu) }
        var tree = Report(items: [Item(name: "All processes", amount: 0)],
                          unit: mode == .memory ? .bytes : (watts ? .watts : .share))
        var ids: [Int32: Int] = [:]
        for row in rows {
            let value: Double
            switch tree.unit {
            case .bytes: value = memory[row.pid, default: 0] / Double(intervals)
            case .watts: value = delta(row, \.energy) / 1e9 / seconds
            case .share: value = 100 * delta(row, \.cpu) / max(cpu, 1)
            }
            ids[row.pid] = tree.items.count
            tree.items.append(Item(name: row.name, amount: value, detail: "PID \(row.pid)"))
        }
        // Keep process-local cost as a separate leaf when expanding a family.
        for row in rows {
            let id = ids[row.pid]!
            var parent = row.parent
            var owner = ids[parent] ?? 0
            var seen: Set<Int32> = [row.pid]
            while let ancestor = last[parent] {
                if !seen.insert(parent).inserted { owner = 0; break }
                parent = ancestor.parent
            }
            tree.items[owner].children.append(id)
        }
        func sum(_ id: Int) -> Double {
            let children = tree.items[id].children
            var total = tree.items[id].amount
            if id != 0 && !children.isEmpty {
                var own = tree.items[id]
                own.children = []
                own.detail += " · Self"
                let leaf = tree.items.count
                tree.items.append(own)
                tree.items[id].children.append(leaf)
            }
            for child in children { total += sum(child) }
            tree.items[id].amount = total
            return total
        }
        _ = sum(0)
        return tree
    }
}

func sample(_ mode: Mode, seconds: Int) -> Report? {
    var samples = Samples()
    let start = ProcessInfo.processInfo.systemUptime
    for tick in 0...(seconds * 2) {
        let delay = start + Double(tick) * 0.5 - ProcessInfo.processInfo.systemUptime
        if delay > 0 { Thread.sleep(forTimeInterval: delay) }
        samples.add(snapshot())
    }
    return samples.report(mode, seconds: ProcessInfo.processInfo.systemUptime - start)
}
