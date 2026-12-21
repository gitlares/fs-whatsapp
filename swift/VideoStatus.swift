import AppKit
import CoreVideo

private var statusMovieKey: UInt8 = 0

/// Presentation only. The Updates card still owns clicks, keyboard and playback.
private final class StatusMovieView: NSView {
    private let picture = CALayer()
    private var serial: UInt64 = 0
    private var retained: CVPixelBuffer?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        picture.contentsGravity = .resizeAspect
        layer?.addSublayer(picture)
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { nil }

    func present(_ movie: FSHMovie) {
        if picture.frame != bounds { picture.frame = bounds }
        guard serial != movie.serial else { return }
        serial = movie.serial
        retained = nil
        if let ptr = movie.surface {
            let buffer = Unmanaged<CVPixelBuffer>.fromOpaque(ptr).takeUnretainedValue()
            if CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
               let surface = CVPixelBufferGetIOSurface(buffer)?.takeUnretainedValue() {
                retained = buffer
                picture.contents = surface
                return
            }
        }
        picture.contents = HistoryMovie.frame(movie)?.cgImage(forProposedRect: nil, context: nil, hints: nil)
    }
}

@_cdecl("fs_status_movie")
public func statusMovie(_ raw: UnsafeMutableRawPointer, _ clip: UnsafePointer<FSHMovie>?,
                        _ rect: UnsafePointer<Float>?) {
    let host = Unmanaged<NSView>.fromOpaque(raw).takeUnretainedValue()
    let previous = objc_getAssociatedObject(host, &statusMovieKey) as? StatusMovieView
    guard let rect, let movie = clip?.pointee, movie.serial != 0 else {
        if let previous {
            previous.removeFromSuperview()
            objc_setAssociatedObject(host, &statusMovieKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
        return
    }
    let view = previous ?? StatusMovieView(frame: .zero)
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    if previous == nil {
        objc_setAssociatedObject(host, &statusMovieKey, view, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        host.addSubview(view)
    }
    let y = CGFloat(rect[1]), height = CGFloat(rect[3])
    let frame = NSRect(x: CGFloat(rect[0]), y: host.isFlipped ? y : host.bounds.height-y-height,
                       width: CGFloat(rect[2]), height: height)
    if view.frame != frame { view.frame = frame }
    view.present(movie)
    CATransaction.commit()
}
