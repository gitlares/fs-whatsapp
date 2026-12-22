import AppKit

/// Only the main conversation window participates. Commands are semantic, bounded,
/// and discarded if the active account or conversation changed before the update.
@MainActor enum FSWindowKeys {
    private static var monitor: Any?
    private static var commands: [String] = []
    private static var owner: UInt64?
    // Bit positions are the native ABI of ui/keys.rs::context.
    private struct Context: OptionSet {
        let rawValue: UInt32
        static let blocked = Self(rawValue: 1)
        static let media = Self(rawValue: 2)
        static let chat = Self(rawValue: 4)
        static let messages = Self(rawValue: 8)
        static let selection = Self(rawValue: 16)
        static let suggestions = Self(rawValue: 32)
        static let recording = Self(rawValue: 64)
        static let conversationSearch = Self(rawValue: 128)
        static let settings = Self(rawValue: 256)
        static let infoEditor = Self(rawValue: 512)
        static let tour = Self(rawValue: 1024)
    }
    private static var flags: Context = []

    static func install(window: NSWindow, wake: @escaping () -> Void) {
        remove()
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak window] event in
            guard let window, event.window === window, window.isKeyWindow,
                  window.attachedSheet == nil, NSApp.modalWindow == nil,
                  owner != nil, !flags.contains(.blocked),
                  (window.firstResponder as? NSTextInputClient)?.hasMarkedText() != true
            else { return event }
            let mods = event.modifierFlags.intersection([.control, .command, .option, .shift])
            let responder = window.firstResponder
            let editor = responder as? NSTextView
            let composer = editor.map { NSStringFromClass(type(of: $0)) == "FSComposerText" } ?? false
            // The native editor owns Tab when it accepts a suggestion.
            if composer, flags.intersection([.media, .suggestions]).isEmpty, event.keyCode == 48, mods.isEmpty || mods == .shift {
                if mods.isEmpty { window.selectNextKeyView(nil) }
                else { window.selectPreviousKeyView(nil) }
                return nil
            }
            let field = editor?.delegate as? NSTextField
            let search = field is NSSearchField || (field?.identifier?.rawValue == "chat-search")
            let editable = editor?.isEditable == true
            let textSelection = (editor?.selectedRange().length ?? 0) != 0
            guard let command = shortcut(event, mods: mods, editable: editable, composer: composer,
                                         empty: editor?.string.isEmpty ?? true, textSelection: textSelection,
                                         search: search, button: responder is NSButton,
                                         table: responder is NSTableView)
            else { return event }
            if commands.count < 32 {
                commands.append(command)
                wake()
            }
            return nil
        }
    }

    static func remove() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        commands.removeAll()
        owner = nil
        flags = []
    }

    fileprivate static func drain(_ state: UInt32, _ scope: UInt64, _ send: (String) -> Void) {
        if owner == scope { commands.forEach(send) }
        commands.removeAll(keepingCapacity: true)
        owner = scope
        flags = Context(rawValue: state)
    }

    // The values here match the context supplied by ui/keys.rs. Never forward
    // the characters typed into a text editor to the shortcut queue.
    private static func shortcut(_ event: NSEvent, mods: NSEvent.ModifierFlags,
                                 editable: Bool, composer: Bool, empty: Bool,
                                 textSelection: Bool, search: Bool, button: Bool,
                                 table: Bool) -> String? {
        let code = event.keyCode
        let key = event.charactersIgnoringModifiers?.lowercased() ?? ""
        if mods == .command, key == "q" { return "quit" }
        // PhotoViewer and MediaReview handle their own keys and focus loops.
        if flags.contains(.media) { return nil }
        if flags.contains(.tour), mods.isEmpty, code == 49, !event.isARepeat,
           !editable || (composer && empty), !button, !table { return "tour-start" }
        let chat = flags.contains(.chat)
        let messages = flags.contains(.messages) && !editable && !table && !button
        let jump = !editable || (composer && empty)
        if mods.isEmpty, code == 53 {
            if composer { return "escape-composer" }
            if search, !flags.contains(.conversationSearch) { return "escape-search" }
            if editable, flags.intersection([.conversationSearch, .settings, .infoEditor]).isEmpty { return nil }
            return "escape"
        }
        if mods == .command {
            switch key {
            case "f": return "find"
            case "k": return "search"
            case "l": return "compose"
            case "n": return "new"
            case "w": return "close"
            case ",": return "settings"
            case "/": return "help"
            case "e" where !editable || composer: return "archive"
            case "c" where !editable && !textSelection && flags.contains(.selection): return "copy-selection"
            case "+", "=": return "larger"
            case "-": return "smaller"
            case "0": return "reset"
            case "1", "2", "3", "4", "5", "6", "7", "8", "9": return key
            default: return code == 119 && chat && jump ? "bottom" : nil
            }
        }
        if mods == [.command, .shift] {
            switch code {
            case 18: return "chats"
            case 19: return "calls"
            case 20: return "updates"
            case 21: return "communities"
            default: break
            }
            switch key {
            case "f": return "search"
            case "l": return "lock"
            case "a": return "switch"
            case "[", "{": return "previous"
            case "]", "}": return "next"
            case "+", "=": return "larger"
            default: return nil
            }
        }
        if mods == .option && (!editable || composer) {
            if code == 125 { return "next" }
            if code == 126 { return "previous" }
        }
        if mods == .shift, messages {
            if code == 109 { return "message-menu" }
            if code == 51 || code == 117 { return "revoke" }
        }
        if !editable, event.characters == "?", mods.isEmpty || mods == .shift { return "help" }
        guard mods.isEmpty else { return nil }
        if flags.contains(.recording), !editable, !button, code == 36 || code == 76 { return "send-recording" }
        // Control-2 and the six navigation keys with a message cursor are
        // handled by HistoryText's own, viewport-aware keyboard monitor.
        if messages {
            switch code {
            case 51, 117: return "delete"
            case 36, 49, 76: return "call-menu"
            default: break
            }
            switch key {
            case "r": return "reply"
            case "g" where !event.isARepeat: return "quote"
            case "e": return "react"
            case "c": return "copy-message"
            case "f": return "forward"
            default: return nil
            }
        }
        guard chat, !table, !button, !editable || composer else { return nil }
        switch code {
        case 115 where jump: return "home"
        case 119 where jump: return "end"
        case 116: return "page-up"
        case 121: return "page-down"
        default: return nil
        }
    }
}

@MainActor
@_cdecl("fs_window_keys_poll")
func fsWindowKeysPoll(_ state: UInt32, _ scope: UInt64, _ context: UnsafeMutableRawPointer,
                      _ receive: @convention(c) (UnsafeMutableRawPointer, UnsafePointer<CChar>) -> Void) {
    FSWindowKeys.drain(state, scope) { command in
        command.withCString { receive(context, $0) }
    }
}
