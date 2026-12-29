import Foundation

enum SlateKind {
    case standby
    case reconnecting
}

/// Paints the Standby / Reconnecting YUY2 slate directly into a packed YUY2 pixel buffer.
///
/// The visual language matches the Windows DirectShow filter: a dark studio frame
/// (Y=24, U=V=128), a subtle camera-body silhouette, an accent lens ring (emerald
/// for Standby, amber for Reconnecting), and a slowly moving amber progress bar.
/// A small built-in pixel font adds readable status text without requiring CoreText
/// or an RGBA intermediate buffer.
enum SlateRenderer {
    static func render(into dst: UnsafeMutableRawPointer,
                       width: Int,
                       height: Int,
                       bytesPerRow: Int,
                       kind: SlateKind,
                       tick: UInt64) {
        guard width >= 2, height >= 2, width % 2 == 0 else { return }

        let background = packed(y: 24, u: 128, v: 128)
        let pairCount = width / 2
        for y in 0..<height {
            let row = dst.advanced(by: y * bytesPerRow).assumingMemoryBound(to: UInt32.self)
            for i in 0..<pairCount {
                row[i] = background
            }
        }

        let centerX = width / 2
        let centerY = height / 2

        // Subtle camera-body silhouette.
        let boxLeft = centerX - 84
        let boxRight = centerX + 84
        let boxTop = centerY - 48
        let boxBottom = centerY + 48
        fillRectPacked(dst, bytesPerRow, width, height,
                       x0: boxLeft, x1: boxRight, y0: boxTop, y1: boxBottom,
                       y: 38, u: 128, v: 128)

        // Accent lens ring.
        let ringY: UInt8 = (kind == .reconnecting) ? 162 : 138
        let ringU: UInt8 = (kind == .reconnecting) ? 72 : 112
        let ringV: UInt8 = (kind == .reconnecting) ? 176 : 104
        let ringColor = packed(y: ringY, u: ringU, v: ringV)
        let outer = 34 * 34
        let inner = 26 * 26
        let ringLeft = max(0, boxLeft & ~1)
        let ringRight = min(width, boxRight)
        let ringTop = max(0, centerY - 36)
        let ringBottom = min(height - 1, centerY + 36)
        if ringTop <= ringBottom {
            for y in ringTop...ringBottom {
                let dy = y - centerY
                let row = dst.advanced(by: y * bytesPerRow).assumingMemoryBound(to: UInt32.self)
                var x = ringLeft
                while x + 1 < ringRight {
                    let dx0 = x - centerX
                    let dx1 = x + 1 - centerX
                    let r0 = dx0 * dx0 + dy * dy
                    let r1 = dx1 * dx1 + dy * dy
                    let in0 = r0 >= inner && r0 <= outer
                    let in1 = r1 >= inner && r1 <= outer
                    if in0 || in1 {
                        row[x / 2] = ringColor
                    }
                    x += 2
                }
            }
        }

        // Slowly scrolling amber bar below the camera body.
        let barTop = centerY + 64
        let barBottom = centerY + 72
        let barLength = 160
        let rawPos = Int((tick &* 12) % UInt64(width))
        let barX = rawPos & ~1
        let firstEnd = min(width, barX + barLength)
        if barTop < height {
            fillRectPacked(dst, bytesPerRow, width, height,
                           x0: barX, x1: firstEnd, y0: barTop, y1: min(height, barBottom),
                           y: 156, u: 90, v: 168)
            let wrap = barX + barLength - width
            if wrap > 0 {
                fillRectPacked(dst, bytesPerRow, width, height,
                               x0: 0, x1: min(width, wrap), y0: barTop, y1: min(height, barBottom),
                               y: 156, u: 90, v: 168)
            }
        }

        let title: String
        let subtitle: String
        switch kind {
        case .standby:
            title = "STANDBY"
            subtitle = "START FUJICAM STUDIO"
        case .reconnecting:
            title = "RECONNECTING"
            subtitle = "WAITING FOR FUJICAM STUDIO"
        }

        let titleScale = width >= 1600 ? 4 : 3
        let titleTop = centerY - 150
        drawText(title, centerX: centerX, top: titleTop, scale: titleScale, luma: 220,
                 into: dst, width: width, height: height, bytesPerRow: bytesPerRow)
        drawText(subtitle, centerX: centerX, top: centerY + 112, scale: 2, luma: 168,
                 into: dst, width: width, height: height, bytesPerRow: bytesPerRow)
    }

    // MARK: - Packed YUY2 helpers

    /// Y0 U Y1 V packed into one native-endian 32-bit word (little-endian hosts).
    private static func packed(y: UInt8, u: UInt8, v: UInt8) -> UInt32 {
        return UInt32(y)
            | (UInt32(u) << 8)
            | (UInt32(y) << 16)
            | (UInt32(v) << 24)
    }

    private static func fillRectPacked(_ dst: UnsafeMutableRawPointer,
                                       _ bytesPerRow: Int,
                                       _ width: Int,
                                       _ height: Int,
                                       x0: Int,
                                       x1: Int,
                                       y0: Int,
                                       y1: Int,
                                       y: UInt8,
                                       u: UInt8,
                                       v: UInt8) {
        let left = max(0, x0 & ~1)
        let right = min(width, x1)
        let top = max(0, y0)
        let bottom = min(height, y1)
        guard left < right, top < bottom else { return }

        let color = packed(y: y, u: u, v: v)
        let pairStart = left / 2
        let pairEnd = (right + 1) / 2
        for rowY in top..<bottom {
            let row = dst.advanced(by: rowY * bytesPerRow).assumingMemoryBound(to: UInt32.self)
            var i = pairStart
            while i < pairEnd {
                row[i] = color
                i += 1
            }
        }
    }

    private static func setPixel(_ dst: UnsafeMutableRawPointer,
                                 _ bytesPerRow: Int,
                                 x: Int,
                                 y: Int,
                                 luma: UInt8) {
        let pairX = x & ~1
        let ptr = dst.advanced(by: y * bytesPerRow + pairX * 2)
        let bytes = ptr.assumingMemoryBound(to: UInt8.self)
        if (x & 1) == 0 {
            bytes[0] = luma
        } else {
            bytes[2] = luma
        }
        // Text is achromatic: neutral chroma for the pair.
        bytes[1] = 128
        bytes[3] = 128
    }

    // MARK: - Tiny 5x7 pixel font

    private static let glyphs: [Character: [UInt8]] = [
        "A": [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        "B": [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        "C": [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        "D": [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        "E": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        "F": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        "G": [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        "I": [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x1F],
        "J": [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        "M": [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        "N": [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        "O": [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        "R": [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        "S": [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        "T": [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        "U": [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        "W": [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        "Y": [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
    ]

    private static func drawText(_ text: String,
                                 centerX: Int,
                                 top: Int,
                                 scale: Int,
                                 luma: UInt8,
                                 into dst: UnsafeMutableRawPointer,
                                 width: Int,
                                 height: Int,
                                 bytesPerRow: Int) {
        let characters = Array(text)
        guard !characters.isEmpty, scale > 0 else { return }
        let glyphWidth = 5
        let glyphHeight = 7
        let spacing = 1
        let textWidth = (characters.count * glyphWidth + (characters.count - 1) * spacing) * scale
        var penX = centerX - textWidth / 2

        for character in characters {
            if let rows = glyphs[character] {
                for row in 0..<glyphHeight {
                    let bits = rows[row]
                    for column in 0..<glyphWidth {
                        if (bits & (1 << (glyphWidth - 1 - column))) != 0 {
                            let px = penX + column * scale
                            let py = top + row * scale
                            for dy in 0..<scale {
                                let y = py + dy
                                guard y >= 0, y < height else { continue }
                                for dx in 0..<scale {
                                    let x = px + dx
                                    guard x >= 0, x < width else { continue }
                                    setPixel(dst, bytesPerRow, x: x, y: y, luma: luma)
                                }
                            }
                        }
                    }
                }
            }
            penX += (glyphWidth + spacing) * scale
        }
    }
}
