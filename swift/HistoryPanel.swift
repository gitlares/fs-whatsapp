import AppKit

// Lightweight inline content. TextKit owns its line, including on resize or
// prepend. No interactive views, gesture recognizers or thumbnail cache per row.
final class HistoryPanel: NSTextAttachmentCell {
    enum Kind { case quote, reactions, call }
    let kind: Kind
    private let heading: NSAttributedString
    private let summary: NSAttributedString
    private let time: NSAttributedString
    private let tint: NSColor
    private let fill: NSColor
    private let icon: String
    private let own: Bool
    private var extent = NSSize.zero

    init(_ kind: Kind, item: FSHItem, frame: FSHFrame, body: NSAttributedString, fonts: HistoryFonts = .system) {
        self.kind = kind
        own = item.own != 0
        let ink = historyColor(frame.text)
        let dim = historyColor(frame.dim)
        let accent = historyColor(item.tint)
        func line(_ text: String, size: CGFloat, weight: NSFont.Weight, color: NSColor) -> NSAttributedString {
            let style = NSMutableParagraphStyle()
            style.lineBreakMode = .byTruncatingTail
            return NSAttributedString(string: text, attributes: [.font: fonts.font(ofSize: size, weight: weight),
                .foregroundColor: color, .paragraphStyle: style])
        }
        time = line(item.footer.string, size: 10.5, weight: .regular, color: dim)
        switch kind {
        case .quote:
            heading = line(item.quote.inline, size: 13, weight: .semibold, color: accent)
            summary = body
            tint = accent
            fill = ink.withAlphaComponent(0.045)
            icon = ""
        case .reactions:
            heading = line(item.reactions.string, size: 13, weight: .regular, color: ink)
            summary = body
            fill = historyColor(frame.bubble_in)
            tint = item.flags & 8 != 0 ? historyColor(frame.mention) : ink.withAlphaComponent(0.08)
            icon = ""
        case .call:
            heading = line(item.text.string, size: 14, weight: .medium, color: ink)
            summary = line(item.call_detail.string, size: 12.5, weight: .regular, color: dim)
            tint = accent
            fill = tint.withAlphaComponent(0.15)
            icon = item.flags & 32 != 0 ? "video" : (own ? "phone.arrow.up.right" : "phone.arrow.down.left")
        }
        super.init(textCell: "")
        setAccessibilityLabel([heading.string, summary.string].filter { !$0.isEmpty }.joined(separator: "\n"))
    }

    required init(coder: NSCoder) { fatalError() }
    override func cellSize() -> NSSize { extent }

    func fit(_ width: CGFloat) {
        let limit = max(1, min(floor(width * 0.65), 560) - 27)
        switch kind {
        case .quote:
            let w = min(limit, 296)
            let box = summary.boundingRect(with: NSSize(width: max(1, w-10), height: .greatestFiniteMagnitude),
                                           options: [.usesLineFragmentOrigin, .usesFontLeading])
            extent = NSSize(width: w, height: 39 + min(46, max(15, ceil(box.height))))
        case .call:
            let detail = summary.length == 0 ? 0 : ceil(summary.size().width) + 8
            extent = NSSize(width: min(limit, 46 + max(ceil(heading.size().width), detail + ceil(time.size().width))), height: 37)
        case .reactions:
            extent = NSSize(width: min(limit, ceil(heading.size().width)+12), height: 29)
        }
    }

    func panelRect(_ box: NSRect, bubble: NSRect) -> NSRect {
        switch kind {
        case .quote:
            return NSRect(x: bubble.minX + 4, y: box.minY-2, width: max(1, bubble.width-8), height: max(1, box.height-4))
        case .reactions:
            return NSRect(x: own ? bubble.maxX-box.width : bubble.minX,
                          y: bubble.maxY, width: box.width, height: 21)
        case .call: return box
        }
    }

    func paint(_ rect: NSRect) {
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        rect.clip()
        fill.setFill()
        switch kind {
        case .quote:
            let shape = NSBezierPath(roundedRect: rect, xRadius: 9, yRadius: 9)
            shape.fill()
            shape.addClip()
            tint.setFill()
            NSRect(x: rect.minX, y: rect.minY, width: 4, height: rect.height).fill()
            let w = max(1, rect.width-25)
            heading.draw(in: NSRect(x: rect.minX+15, y: rect.minY+7, width: w, height: 16))
            summary.draw(with: NSRect(x: rect.minX+15, y: rect.minY+25, width: w, height: rect.height-29),
                         options: [.usesLineFragmentOrigin, .usesFontLeading, .truncatesLastVisibleLine])
        case .reactions:
            let pill = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 10, yRadius: 10)
            pill.fill()
            tint.setStroke()
            pill.stroke()
            heading.draw(in: rect.insetBy(dx: 6, dy: 2))
        case .call:
            NSBezierPath(ovalIn: NSRect(x: rect.minX, y: rect.midY-18, width: 36, height: 36)).fill()
            let config = NSImage.SymbolConfiguration(pointSize: 16, weight: .medium)
                .applying(.init(paletteColors: [tint]))
            if let symbol = NSImage(systemSymbolName: icon, accessibilityDescription: nil)?.withSymbolConfiguration(config) {
                symbol.draw(in: NSRect(x: rect.minX+18-symbol.size.width/2, y: rect.midY-symbol.size.height/2,
                                       width: symbol.size.width, height: symbol.size.height),
                            from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            }
            let width = max(1, rect.width-46)
            heading.draw(in: NSRect(x: rect.minX+46, y: rect.minY+1, width: width, height: 18))
            let stamp = ceil(time.size().width)
            summary.draw(in: NSRect(x: rect.minX+46, y: rect.minY+20, width: max(0,width-stamp-8), height: 17))
            time.draw(at: NSPoint(x: rect.maxX-stamp, y: rect.minY+21))
        }
    }
}
