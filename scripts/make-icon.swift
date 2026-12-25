#!/usr/bin/env swift
// Zeichnet das Programm-Icon: abgerundetes Quadrat mit Verlauf ACCENT → ACCENT2,
// darauf ein weißes Auge, dessen rote Pupille zur Hälfte schon dunkel ist.
// Aufruf: swift scripts/make-icon.swift   → assets/icon.png und assets/icon-256.png
import AppKit

func color(_ hex: Int) -> NSColor {
    NSColor(srgbRed: CGFloat((hex >> 16) & 255) / 255, green: CGFloat((hex >> 8) & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: 1)
}

func circle(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) -> NSBezierPath {
    NSBezierPath(ovalIn: NSRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
}

func draw(size: Int) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size,
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let scale = CGFloat(size) / 1024
    let t = NSAffineTransform(); t.scale(by: scale); t.concat()

    let square = NSBezierPath(roundedRect: NSRect(x: 64, y: 64, width: 896, height: 896),
                              xRadius: 200, yRadius: 200)
    NSGradient(starting: color(0x1757B8), ending: color(0x0B78A8))!.draw(in: square, angle: -90)

    let eye = NSBezierPath()
    eye.move(to: NSPoint(x: 140, y: 512))
    eye.curve(to: NSPoint(x: 884, y: 512), controlPoint1: NSPoint(x: 330, y: 820),
              controlPoint2: NSPoint(x: 694, y: 820))
    eye.curve(to: NSPoint(x: 140, y: 512), controlPoint1: NSPoint(x: 694, y: 204),
              controlPoint2: NSPoint(x: 330, y: 204))
    color(0xFFFFFF).setFill(); eye.fill()

    color(0x5B7FA6).setFill(); circle(512, 512, 205).fill()
    // Links noch rot, rechts korrigiert.
    for (x, hex) in [(CGFloat(0), 0xE0202C), (CGFloat(512), 0x111418)] {
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(rect: NSRect(x: x, y: 0, width: 512, height: 1024)).addClip()
        color(hex).setFill(); circle(512, 512, 130).fill()
        NSGraphicsContext.restoreGraphicsState()
    }
    color(0xFFFFFF).setFill(); circle(566, 570, 36).fill()

    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

for (name, size) in [("icon.png", 1024), ("icon-256.png", 256)] {
    try! draw(size: size).write(to: URL(fileURLWithPath: "assets/\(name)"))
}
