import AppKit

/// Coordinates in the flipped detail pane. Match the chat header at every
/// zoom level and keep the content inside even a temporarily collapsed pane.
struct CommunityLayout {
    let header: NSRect
    let body: NSRect

    init(bounds: NSRect, scale: CGFloat = 1) {
        let height = min(bounds.height, 60 * scale)
        header = NSRect(x: bounds.minX, y: bounds.minY, width: bounds.width, height: height)
        let padding = 20 * scale
        body = NSRect(x: bounds.minX + min(padding, bounds.width / 2),
                      y: header.maxY + min(padding, (bounds.height - height) / 2),
                      width: max(0, bounds.width - 2 * padding),
                      height: max(0, bounds.height - height - 2 * padding))
    }
}

// The window owns one split view. Empty space must continue to accept events
// in the underlying window (e.g. title dragging and the remaining controls).
class WorkspacePane: NSView {
    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let hit = super.hitTest(point)
        return hit === self ? nil : hit
    }
}

final class WorkspaceCanvas: WorkspacePane {
    weak var eventHost: NSView?
}

final class WorkspaceSplit: NSSplitView, NSSplitViewDelegate {
    let sidebar = WorkspacePane()
    let detail = WorkspacePane()
    let canvas = WorkspaceCanvas()
    let inspector = WorkspacePane()
    let inspectorCanvas = WorkspaceCanvas()
    private var inspectorKind: Int32 = 0
    private var inspectorWidth: CGFloat = 0
    private var inspectorRange: ClosedRange<CGFloat>?
    private var inspectorOffset: CGFloat?
    private var inspectorChange: CGFloat?
    private var zoom: CGFloat = 1
    private var rail: CGFloat = 0
    private var limits: ClosedRange<CGFloat> = 0...0
    private var requested: CGFloat = 0
    private var dragOffset: CGFloat?
    private var changed = false
    private var interactive = false
    private let wake: @convention(c) () -> Void

    // The host draws the one-pixel theme separator at the shared boundary.
    override var dividerThickness: CGFloat { 0 }
    override var isOpaque: Bool { false }
    override func drawDivider(in rect: NSRect) {}

    init(host: NSView, wake: @escaping @convention(c) () -> Void) {
        self.wake = wake
        super.init(frame: host.bounds)
        isVertical = true
        dividerStyle = .thin
        delegate = self
        autoresizingMask = [.width, .height]
        sidebar.clipsToBounds = true
        detail.clipsToBounds = true
        addArrangedSubview(sidebar)
        addArrangedSubview(detail)
        inspector.clipsToBounds = true
        addArrangedSubview(inspector)
        inspector.addSubview(inspectorCanvas)
        inspectorCanvas.eventHost = host
        canvas.eventHost = host
        detail.addSubview(canvas)
        host.addSubview(self, positioned: .below, relativeTo: nil)
    }

    required init?(coder: NSCoder) { nil }

    func splitView(_ splitView: NSSplitView, canCollapseSubview subview: NSView) -> Bool { false }

    func splitView(_ splitView: NSSplitView, resizeSubviewsWithOldSize oldSize: NSSize) {
        place()
    }

    private func place() {
        let width = min(bounds.width, (rail + min(limits.upperBound, max(limits.lowerBound, requested))) * zoom)
        let left = NSRect(x: 0, y: 0, width: width, height: bounds.height)
        let side = min(inspectorWidth * zoom, bounds.width - width)
        let edge = bounds.width - side
        let right = NSRect(x: width, y: 0, width: edge - width, height: bounds.height)
        let last = NSRect(x: edge, y: 0, width: side, height: bounds.height)
        if inspector.frame != last {
            inspector.frame = last
            inspectorCanvas.frame = bounds.offsetBy(dx: -edge, dy: 0)
            window?.invalidateCursorRects(for: self)
        }
        // History, glass and hit regions all use the same window coordinates.
        let content = bounds.offsetBy(dx: -width, dy: 0)
        if sidebar.frame != left {
            sidebar.frame = left
            window?.invalidateCursorRects(for: self)
        }
        if detail.frame != right { detail.frame = right }
        if canvas.frame != content { canvas.frame = content }
    }

    // A narrow window may temporarily clamp the list. Only a deliberate
    // divider move writes back to the saved preference.
    func update(width: CGFloat, rail: CGFloat, limits: ClosedRange<CGFloat>,
                zoom: CGFloat, visible: Bool, enabled: Bool) -> CGFloat? {
        if zoom != self.zoom || !visible || !enabled {
            dragOffset = nil
            inspectorOffset = nil
        }
        self.zoom = zoom
        self.rail = rail
        self.limits = limits
        if !changed { requested = width }
        if isHidden == visible { isHidden = !visible }
        if interactive != enabled {
            interactive = enabled
            window?.invalidateCursorRects(for: self)
        }
        place()
        defer { changed = false }
        return changed ? requested : nil
    }

    // Rust supplies the visible portion while the panel slides. Don't
    // enable resizing until the animation finishes, or on floating panels.
    func layoutInspector(kind: Int32, width: CGFloat, range: ClosedRange<CGFloat>?) {
        if kind != inspectorKind || range == nil {
            inspectorOffset = nil
            inspectorChange = nil
        }
        if (range == nil) != (inspectorRange == nil) {
            window?.invalidateCursorRects(for: self)
        }
        inspectorKind = kind
        inspectorWidth = width
        inspectorRange = range
        place()
    }

    func takeInspectorChange() -> (Int32, CGFloat)? {
        guard let value = inspectorChange else { return nil }
        inspectorChange = nil
        return (inspectorKind, value)
    }

    private var inspectorGrip: NSRect {
        NSRect(x: inspector.frame.minX - 4, y: 0, width: 8, height: bounds.height)
    }

    private var grip: NSRect {
        NSRect(x: sidebar.frame.maxX - 4, y: 0, width: 8, height: bounds.height)
    }

    override func resetCursorRects() {
        guard interactive && !isHidden else { return }
        addCursorRect(grip, cursor: .resizeLeftRight)
        if inspectorRange != nil { addCursorRect(inspectorGrip, cursor: .resizeLeftRight) }
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        guard !isHidden else { return nil }
        let local = convert(point, from: superview)
        if interactive && (grip.contains(local) || (inspectorRange != nil && inspectorGrip.contains(local))) {
            return self
        }
        let hit = super.hitTest(point)
        return hit === self ? nil : hit
    }

    // Avoid AppKit's nested divider tracking loop. Returning to the main
    // queue between events lets the message text reflow during the drag.
    override func mouseDown(with event: NSEvent) {
        guard interactive else { return }
        let p = convert(event.locationInWindow, from: nil)
        if inspectorRange != nil && inspectorGrip.contains(p) {
            inspectorOffset = p.x - inspector.frame.minX
        } else if grip.contains(p) {
            dragOffset = p.x - sidebar.frame.maxX
        }
    }

    override func mouseDragged(with event: NSEvent) {
        if let inspectorOffset, let range = inspectorRange {
            let x = convert(event.locationInWindow, from: nil).x - inspectorOffset
            let next = min(range.upperBound, max(range.lowerBound, ((bounds.width - x) / zoom).rounded()))
            guard next != inspectorWidth else { return }
            inspectorWidth = next
            inspectorChange = next
            place()
            wake()
            return
        }
        guard let dragOffset else { return }
        let x = convert(event.locationInWindow, from: nil).x - dragOffset
        let next = min(limits.upperBound, max(limits.lowerBound, (x / zoom - rail).rounded()))
        guard next != requested else { return }
        requested = next
        changed = true
        place()
        wake()
    }

    override func mouseUp(with event: NSEvent) {
        dragOffset = nil
        inspectorOffset = nil
    }
}

private var workspaceKey: UInt8 = 0

@_cdecl("fs_workspace")
public func syncWorkspace(_ raw: UnsafeMutableRawPointer, _ width: Double, _ rail: Double,
                          _ minimum: Double, _ maximum: Double, _ zoom: Double,
                          _ visible: Bool, _ enabled: Bool, _ wake: @escaping @convention(c) () -> Void,
                          _ sidebar: UnsafeMutablePointer<UnsafeMutableRawPointer?>,
                          _ detail: UnsafeMutablePointer<UnsafeMutableRawPointer?>,
                          _ inspector: UnsafeMutablePointer<UnsafeMutableRawPointer?>,
                          _ kind: UnsafeMutablePointer<Int32>,
                          _ change: UnsafeMutablePointer<Double>) -> Double {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let split: WorkspaceSplit
    if let existing = objc_getAssociatedObject(host, &workspaceKey) as? WorkspaceSplit {
        split = existing
    } else {
        split = WorkspaceSplit(host: host, wake: wake)
        objc_setAssociatedObject(host, &workspaceKey, split, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    sidebar.pointee = Unmanaged.passUnretained(split.sidebar).toOpaque()
    detail.pointee = Unmanaged.passUnretained(split.canvas).toOpaque()
    inspector.pointee = Unmanaged.passUnretained(split.inspectorCanvas).toOpaque()
    if let (id, width) = split.takeInspectorChange() {
        kind.pointee = id
        change.pointee = width
    }
    return split.update(width: width, rail: rail, limits: minimum...maximum,
                        zoom: zoom, visible: visible, enabled: enabled) ?? -1
}

@_cdecl("fs_workspace_finish")
public func finishWorkspace(_ raw: UnsafeMutableRawPointer, _ kind: Int32, _ width: Double,
                            _ minimum: Double, _ maximum: Double, _ visible: Bool) {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    guard let split = objc_getAssociatedObject(host, &workspaceKey) as? WorkspaceSplit else { return }
    if !visible { split.isHidden = true }
    split.layoutInspector(kind: kind, width: width, range: minimum > 0 ? minimum...maximum : nil)
}
