// Run with scripts/with-build as documented in PLAN-SWIFT.md.
// The window stays offscreen and the pasteboard is private to this test.
import AppKit

@main
struct HistoryTests {
    private static func check(_ ok: Bool, line: Int = #line) {
        if !ok {
            print("History check failed at line \(line)")
            exit(1)
        }
    }

    static func main() {
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 700, height: 500),
                              styleMask: [.titled], backing: .buffered, defer: false)
        let host = window.contentView!
        let view = Unmanaged.passUnretained(host).toOpaque()
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        var state = FSHState()
        var frame = FSHFrame()
        frame.ppp = window.backingScaleFactor
        frame.w = 700
        frame.h = 500
        frame.inset_top = 60
        frame.inset_bottom = 50

        func sync(_ mode: UInt8, _ keys: Range<Int>) {
            let body = Array("Hola 😃\r\nmañana".utf8)
            let header = Array("[12:00] A: ".utf8)
            body.withUnsafeBufferPointer { bytes in
                header.withUnsafeBufferPointer { prefix in
                    let items = keys.map { key -> FSHItem in
                        var item = FSHItem()
                        item.key = UInt64(key)
                        item.own = UInt8(key % 2)
                        item.tick = 4
                        item.text = FSHStr(ptr: bytes.baseAddress, len: bytes.count)
                        item.header = FSHStr(ptr: prefix.baseAddress, len: prefix.count)
                        return item
                    }
                    items.withUnsafeBufferPointer { rows in
                        frame.mode = mode
                        frame.items = rows.baseAddress
                        frame.item_count = rows.count
                        check(syncHistory(view, &frame, &state, { _, _ in }))
                        frame.items = nil
                        frame.item_count = 0
                    }
                }
            }
        }

        sync(1, 100..<180)
        check(state.messages == 80 && state.at_bottom == 1 && state.bottom_key == 179)
        let scroll = host.subviews.compactMap { $0 as? NSScrollView }.first!
        let text = scroll.documentView as! HistoryText
        let start = text.start(of: 110)!
        func copied(until key: UInt64) -> String? {
            text.setSelectedRange(NSRange(location: start, length: text.start(of: key)! - start))
            check(text.writeSelection(to: board, types: [.string]))
            return board.string(forType: .string)
        }
        check(copied(until: 111) == "Hola 😃\nmañana")
        check(copied(until: 112) == "[12:00] A: Hola 😃\nmañana\n[12:00] A: Hola 😃\nmañana")
        let glyph = text.layout.glyphIndexForCharacter(at: start)
        let used = text.layout.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
        let point = NSPoint(x: 30, y: used.midY + text.textContainerOrigin.y)
        check(text.hit(point)?.0 == 110)
        check(text.hit(NSPoint(x: 650, y: point.y), beside: true)?.0 == 110)
        frame.scroll_key = 130
        sync(0, 0..<0)
        frame.scroll_key = 0
        let anchor = state.top_key
        let y = text.lineY(text.start(of: anchor)!) - state.offset
        check(state.at_bottom == 0 && abs(text.lineY(text.start(of: 130)!) - state.offset - 68) <= 1)
        sync(3, 90..<100)
        check(state.top_key == anchor && state.messages == 90)
        frame.w = 525
        sync(0, 0..<0)
        check(state.top_key == anchor && abs(text.lineY(text.start(of: anchor)!) - state.offset - y) <= 1)
        sync(1, 85..<180)
        check(state.top_key == anchor && abs(text.lineY(text.start(of: anchor)!) - state.offset - y) <= 1)
        sync(2, 180..<181)
        check(state.top_key == anchor)
        sync(2, 181..<182)
        check(state.at_bottom == 1 && state.bottom_key == 181)
        frame.page = -2
        sync(0, 0..<0)
        check(state.top_key == 85 && state.at_bottom == 0)
        frame.page = 1
        let oldOffset = state.offset
        sync(0, 0..<0)
        check(state.offset > oldOffset && state.at_bottom == 0)
        frame.page = 0
        frame.scroll_bottom = 1
        sync(0, 0..<0)
        check(state.at_bottom == 1)
        frame.scroll_bottom = 0
        check(syncHistory(view, nil, &state, { _, _ in }) && scroll.isHidden)
        sync(0, 0..<0)
        check(!scroll.isHidden && host.subviews.count == 2)
        removeHistory(view)
        check(host.subviews.isEmpty)
        print("History tests passed")
    }
}
