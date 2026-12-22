// Draw the website's treemap at 1024 px in AppKit's bottom-left coordinates.
import AppKit

func color(_ rgb: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(rgb >> 16) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
            blue: CGFloat(rgb & 255) / 255, alpha: 1)
}

func tile(_ rect: NSRect, _ radius: CGFloat, _ light: Int, _ dark: Int) {
    let path = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
    NSGraphicsContext.saveGraphicsState()
    let shadow = NSShadow()
    shadow.shadowColor = NSColor.black.withAlphaComponent(0.32)
    shadow.shadowBlurRadius = 16
    shadow.shadowOffset = NSSize(width: 0, height: -10)
    shadow.set()
    color(dark).setFill()
    path.fill()
    NSGraphicsContext.restoreGraphicsState()

    NSGradient(starting: color(light), ending: color(dark))!.draw(in: path, angle: -65)
    NSGraphicsContext.saveGraphicsState()
    path.addClip()
    NSColor.white.withAlphaComponent(0.28).setStroke()
    path.lineWidth = 6
    path.stroke()
    NSGraphicsContext.restoreGraphicsState()
}

let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 1024, pixelsHigh: 1024,
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
tile(NSRect(x: 100, y: 100, width: 824, height: 824), 186, 0x243d60, 0x061024)
tile(NSRect(x: 192, y: 192, width: 316, height: 640), 62, 0x94daff, 0x338afa)
tile(NSRect(x: 540, y: 548, width: 292, height: 284), 56, 0x499cff, 0x164fea)
tile(NSRect(x: 540, y: 192, width: 166, height: 324), 42, 0x357bf1, 0x143da0)
tile(NSRect(x: 738, y: 192, width: 94, height: 324), 34, 0xe1faff, 0x7ec5ff)
NSGraphicsContext.current = nil
try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
