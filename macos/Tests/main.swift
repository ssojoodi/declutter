import Foundation
#if canImport(CoreGraphics)
import CoreGraphics
#endif

let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
defer { try? FileManager.default.removeItem(at: folder) }
let file = folder.appendingPathComponent("A file ☀")
try Data(repeating: 12, count: 8192).write(to: file)
try FileManager.default.linkItem(at: file, to: folder.appendingPathComponent("alias"))
let sparse = folder.appendingPathComponent("vm.img")
try Data().write(to: sparse)
let handle = try FileHandle(forWritingTo: sparse)
try handle.truncate(atOffset: 1 << 30)
try handle.close()
let disk = scan(folder)!
let root = disk.items[0]
precondition(root.children.count == 3 && root.logical == Double(1 << 30) + 16384)
precondition(disk.items.contains { $0.name == "A file ☀" })
precondition(disk.items[disk.ranked(0, logical: true)[0]].detail == "Sparse")
precondition(root.amount == disk.items.first { $0.name == "alias" }!.amount + disk.items.first { $0.name == "vm.img" }!.amount)
precondition(scan(file) == nil)

func row(_ pid: Int32, _ parent: Int32, _ rss: UInt64, _ cpu: UInt64, _ energy: UInt64 = 0) -> Reading {
    Reading(pid: pid, parent: parent, name: "Test", start: 1, rss: rss, cpu: cpu, energy: energy)
}
var samples = Samples()
samples.add([row(2,1,100,10), row(3,2,50,20)])
samples.add([row(2,1,200,20), row(3,2,50,50)])
let memory = samples.report(.memory, seconds: 1)!
precondition(memory.items[0].amount == 200 && memory.items[0].children == [1])
precondition(memory.items[1].children.count == 2)
let share = samples.report(.power, seconds: 1)!
precondition(share.unit == .share && share.items[2].amount == 75)
samples.add([row(2,1,200,30,4_000_000_000)])
let power = samples.report(.power, seconds: 2)!
precondition(power.unit == .watts && power.items[0].amount == 2)
let layout = tiles([3,1,0], in: CGSize(width: 400, height: 100)) { Double($0) }
precondition(layout.count == 2 && layout[0].frame.width == 300 && layout[1].frame.minX == 300)
print("Disk bridge, process families, power fallback and treemap passed")

#if os(macOS)
let live = snapshot()
precondition(!live.isEmpty && live.allSatisfy { $0.pid != ProcessInfo.processInfo.processIdentifier })
precondition(sample(.memory, seconds: 1)!.items[0].amount > 0)
let livePower = sample(.power, seconds: 1)!
print("Native process sampling passed", live.count, "readable processes, power unit", livePower.unit)
#endif

precondition(Item(name: "Empty", amount: 0, folder: true).action == .explore)
precondition(disk.items[root.children[0]].action == .inspect)
precondition(memory.items[1].action == .explore)
precondition(memory.items[2].action == .inspect)
precondition(share.items[2].action == .inspect)
print("Folder, file and process actions passed")

var inspector = InspectorState()
precondition(!inspector.visible && inspector.selection == nil)
inspector.inspect(2)
inspector.visible.toggle()
precondition(!inspector.visible && inspector.selection == 2)
inspector.visible.toggle()
precondition(inspector.visible && inspector.selection == 2)
inspector.clearSelection()
precondition(inspector.visible && inspector.selection == nil)
inspector.visible = false
inspector.clearSelection()
precondition(!inspector.visible)
inspector.inspect(3)
precondition(inspector.visible && inspector.selection == 3)
print("Inspector collapse, restore, reset and reopen passed")
