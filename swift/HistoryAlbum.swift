import AppKit

// One TextKit attachment per grid, with a separate message key per tile.
final class HistoryAlbum: NSTextAttachmentCell {
    let tiles: [HistoryMedia]
    private let buttons: [(Int32, NSAttributedString)]
    private let accent: NSColor
    var hasActions: Bool { !buttons.isEmpty }
    private var extent = NSSize.zero

    init(_ tiles: [HistoryMedia], frame: FSHFrame, fonts: HistoryFonts = .system) {
        self.tiles = tiles
        accent = historyColor(frame.mention)
        var titles: [(Int32, String)] = []
        if tiles.contains(where: { $0.downloadState == 0 }) { titles.append((22, frame.save_all.string)) }
        if tiles.contains(where: { $0.downloadState == 1 || $0.downloadState == 3 }) {
            titles.append((23, frame.download_all.string))
        }
        buttons = titles.map { (code, title) in
            let style = NSMutableParagraphStyle()
            style.alignment = .center
            style.lineBreakMode = .byTruncatingTail
            return (code, NSAttributedString(string: title, attributes: [.foregroundColor: NSColor.white,
                .font: fonts.font(ofSize: 12, weight: .medium), .paragraphStyle: style]))
        }
        super.init(textCell: "")
    }

    required init(coder: NSCoder) { fatalError() }

    func fit(_ width: CGFloat) {
        let side = min(320, max(1, floor(width * 0.65) - 27))
        let rows = CGFloat((tiles.count + 1) / 2)
        extent = NSSize(width: side, height: rows * max(1, (side-4)/2) + (rows-1)*4)
    }

    override func cellSize() -> NSSize { extent }
    override func draw(withFrame frame: NSRect, in controlView: NSView?) {}

    func tile(_ i: Int, in frame: NSRect) -> NSRect {
        let half = max(1, (frame.width - 4) / 2)
        return NSRect(x: i % 2 == 1 ? frame.maxX - half : frame.minX,
                      y: frame.minY + CGFloat(i/2) * (half + 4),
                      width: half, height: half)
    }

    private func button(_ i: Int, in frame: NSRect) -> NSRect {
        let limit = max(1, (frame.width - 6) / CGFloat(buttons.count))
        let w = min(limit, ceil(buttons[i].1.size().width) + 36)
        let x = i == 0 ? frame.minX : button(0, in: frame).maxX + 6
        return NSRect(x: x, y: frame.maxY - 32, width: w, height: 32)
    }

    func action(at point: NSPoint, in frame: NSRect) -> Int32? {
        for i in buttons.indices where button(i, in: frame).contains(point) { return buttons[i].0 }
        return nil
    }

    func paint(_ frame: NSRect, in view: HistoryText) {
        for (i, card) in tiles.enumerated() { card.paint(tile(i, in: frame), in: view) }
    }

    func paintActions(_ frame: NSRect) {
        for (i, button) in buttons.enumerated() {
            let rect = self.button(i, in: frame)
            accent.setFill()
            NSBezierPath(roundedRect: rect, xRadius: 16, yRadius: 16).fill()
            button.1.draw(in: rect.insetBy(dx: 4, dy: 8))
        }
    }
}

final class HistoryAlbumControls: NSTextAttachmentCell {
    let album: HistoryAlbum

    init(_ album: HistoryAlbum) {
        self.album = album
        super.init(textCell: "")
    }
    required init(coder: NSCoder) { fatalError() }
    override func cellSize() -> NSSize { NSSize(width: album.cellSize().width, height: 39) }
    override func draw(withFrame frame: NSRect, in controlView: NSView?) {}
}
