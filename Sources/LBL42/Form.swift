import AppKit
import Shared

/// Closure targets for controls built in code.
private final class ActionBox: NSObject {
    let run: (NSControl) -> Void
    init(_ run: @escaping (NSControl) -> Void) { self.run = run }
    @objc func fire(_ sender: NSControl) { run(sender) }
}

private var actionKey = 0

extension NSControl {
    @discardableResult
    func onAction(_ run: @escaping (NSControl) -> Void) -> Self {
        let box = ActionBox(run)
        objc_setAssociatedObject(self, &actionKey, box, .OBJC_ASSOCIATION_RETAIN)
        target = box
        action = #selector(ActionBox.fire(_:))
        return self
    }
}

/// A text field that reports every keystroke (for live preview) and the end of editing.
final class LiveField: NSTextField, NSTextFieldDelegate {
    var onChange: ((String) -> Void)?
    var onEnd: ((String) -> Void)?

    convenience init(_ value: String, placeholder: String = "", multiline: Bool = false) {
        self.init(string: value)
        placeholderString = placeholder
        delegate = self
        if multiline {
            usesSingleLineMode = false
            cell?.wraps = true
            cell?.isScrollable = false
            lineBreakMode = .byWordWrapping
        }
    }

    func controlTextDidChange(_ obj: Notification) { onChange?(stringValue) }
    func controlTextDidEndEditing(_ obj: Notification) { onEnd?(stringValue) }

    /// Return inserts a line break in multi-line fields (Option-Return is not needed).
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(NSResponder.insertNewline(_:)), !usesSingleLineMode {
            textView.insertNewlineIgnoringFieldEditor(nil)
            return true
        }
        return false
    }
}

/// A vertical form: section titles and label/control rows, rebuilt whenever its subject changes.
final class FormView: NSView {
    let stack = NSStackView()
    private let scroll = NSScrollView()

    override init(frame: NSRect) {
        super.init(frame: frame)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 14, left: 14, bottom: 18, right: 14)
        stack.translatesAutoresizingMaskIntoConstraints = false
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(stack)
        scroll.documentView = document
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.autohidesScrollers = true
        scroll.translatesAutoresizingMaskIntoConstraints = false
        addSubview(scroll)
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: topAnchor), scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor), scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            document.leadingAnchor.constraint(equalTo: scroll.contentView.leadingAnchor),
            document.trailingAnchor.constraint(equalTo: scroll.contentView.trailingAnchor),
            document.topAnchor.constraint(equalTo: scroll.contentView.topAnchor),
            stack.leadingAnchor.constraint(equalTo: document.leadingAnchor), stack.trailingAnchor.constraint(equalTo: document.trailingAnchor),
            stack.topAnchor.constraint(equalTo: document.topAnchor), stack.bottomAnchor.constraint(equalTo: document.bottomAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    func clear() { stack.arrangedSubviews.forEach { $0.removeFromSuperview() } }

    /// True while one of this form's fields is being typed in (rebuilding would drop the caret).
    var isEditing: Bool {
        guard let editor = window?.firstResponder as? NSTextView, editor.isFieldEditor,
              let field = editor.delegate as? NSView else { return false }
        return field.isDescendant(of: self)
    }

    private func fill(_ view: NSView) {
        stack.addArrangedSubview(view)
        view.translatesAutoresizingMaskIntoConstraints = false
        view.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -28).isActive = true
    }

    func title(_ text: String, big: Bool = false) {
        let label = NSTextField(labelWithString: text)
        label.font = .systemFont(ofSize: big ? 15 : 12, weight: big ? .bold : .semibold)
        label.textColor = big ? .labelColor : .secondaryLabelColor
        if stack.arrangedSubviews.count > 0 { stack.setCustomSpacing(16, after: stack.arrangedSubviews.last!) }
        fill(label)
    }

    func note(_ text: String, color: NSColor = .secondaryLabelColor) {
        let label = NSTextField(wrappingLabelWithString: text)
        label.font = .systemFont(ofSize: 11.5)
        label.textColor = color
        fill(label)
    }

    /// A control filling the width.
    func add(_ view: NSView, height: CGFloat? = nil) {
        fill(view)
        if let height { view.heightAnchor.constraint(equalToConstant: height).isActive = true }
    }

    /// "Label   [control]" on one line.
    func row(_ label: String, _ views: NSView...) {
        let text = NSTextField(labelWithString: label)
        text.font = .systemFont(ofSize: 12)
        text.alignment = .right
        text.translatesAutoresizingMaskIntoConstraints = false
        text.widthAnchor.constraint(equalToConstant: 88).isActive = true
        let line = NSStackView(views: [text] + views)
        line.spacing = 6
        line.alignment = .firstBaseline
        fill(line)
    }

    /// Several controls on one line.
    func line(_ views: NSView...) {
        let line = NSStackView(views: views)
        line.spacing = 6
        fill(line)
    }

    func field(_ value: String, width: CGFloat? = nil, placeholder: String = "", multiline: Bool = false,
               change: @escaping (String) -> Void) -> LiveField {
        let f = LiveField(value, placeholder: placeholder, multiline: multiline)
        f.onChange = change
        if let width {
            f.translatesAutoresizingMaskIntoConstraints = false
            f.widthAnchor.constraint(equalToConstant: width).isActive = true
        }
        return f
    }

    func numberField(_ value: Double, width: CGFloat = 56, change: @escaping (Double) -> Void) -> LiveField {
        let f = field(mm(value), width: width) { text in if let v = number(text) { change(v) } }
        f.alignment = .right
        return f
    }

    func check(_ title: String, _ on: Bool, change: @escaping (Bool) -> Void) -> NSButton {
        let b = NSButton(checkboxWithTitle: title, target: nil, action: nil)
        b.state = on ? .on : .off
        b.onAction { change(($0 as! NSButton).state == .on) }
        return b
    }

    func popup(_ items: [(id: String, title: String)], selected: String, change: @escaping (String) -> Void) -> NSPopUpButton {
        let p = NSPopUpButton(frame: .zero, pullsDown: false)
        for item in items {
            p.addItem(withTitle: item.title)
            p.lastItem?.representedObject = item.id
        }
        if let i = items.firstIndex(where: { $0.id == selected }) { p.selectItem(at: i) }
        p.onAction { control in
            if let id = (control as! NSPopUpButton).selectedItem?.representedObject as? String { change(id) }
        }
        return p
    }

    func button(_ title: String, symbol: String? = nil, run: @escaping () -> Void) -> NSButton {
        let b = NSButton(title: title, target: nil, action: nil)
        b.bezelStyle = .rounded
        if let symbol { b.image = Theme42.symbol(symbol); b.imagePosition = .imageLeading }
        b.onAction { _ in run() }
        return b
    }

    func segmented(_ titles: [String], selected: Int, change: @escaping (Int) -> Void) -> NSSegmentedControl {
        let s = NSSegmentedControl(labels: titles, trackingMode: .selectOne, target: nil, action: nil)
        s.selectedSegment = selected
        s.onAction { change(($0 as! NSSegmentedControl).selectedSegment) }
        return s
    }
}

final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}
