import Foundation

struct Tile: Identifiable {
    let id: Int
    let frame: CGRect
}

// Only draw the leading items. The ranked list always includes every child.
func tiles(_ ids: [Int], in size: CGSize, weight: (Int) -> Double) -> [Tile] {
    var result: [Tile] = []
    func divide(_ group: ArraySlice<Int>, _ rect: CGRect) {
        guard let first = group.first else { return }
        if group.count == 1 {
            result.append(Tile(id: first, frame: rect))
            return
        }
        let total = group.reduce(0.0) { $0 + weight($1) }
        var left = weight(first)
        var count = 1
        for id in group.dropFirst().dropLast() {
            if abs(left + weight(id) - total / 2) >= abs(left - total / 2) { break }
            left += weight(id)
            count += 1
        }
        let across = rect.width >= rect.height
        let extent = across ? rect.width : rect.height
        let (a, b) = rect.divided(atDistance: extent * left / total, from: across ? .minXEdge : .minYEdge)
        divide(group.prefix(count), a)
        divide(group.dropFirst(count), b)
    }
    divide(ids.prefix(12).filter { weight($0) > 0 }[...], CGRect(origin: .zero, size: size))
    return result
}
