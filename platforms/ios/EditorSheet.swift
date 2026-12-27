import UIKit
import UniformTypeIdentifiers

struct EditorPayload: Decodable {
    let colors: [Int32]
    let value: String
    let hint: String
    let multiline: Bool
    let password: Bool
}

struct EditorPalette {
    let bg: UIColor
    let fg: UIColor
    let dim: UIColor
    let accent: UIColor
    let green: UIColor
    let orange: UIColor
    let blue: UIColor

    init(colors: [Int32]) {
        func at(_ index: Int, fallback: Int32) -> UIColor {
            let raw = index < colors.count ? colors[index] : fallback
            let u = UInt32(bitPattern: raw)
            return UIColor(
                red: CGFloat((u >> 16) & 0xFF) / 255.0,
                green: CGFloat((u >> 8) & 0xFF) / 255.0,
                blue: CGFloat(u & 0xFF) / 255.0,
                alpha: CGFloat((u >> 24) & 0xFF) / 255.0
            )
        }
        bg = at(0, fallback: Int32(bitPattern: 0xFF101017))
        fg = at(1, fallback: Int32(bitPattern: 0xFFE3E1F4))
        dim = at(2, fallback: Int32(bitPattern: 0xFFA3A1BB))
        accent = at(3, fallback: Int32(bitPattern: 0xFFB9A2FF))
        green = at(4, fallback: Int32(bitPattern: 0xFF64E3BE))
        orange = at(5, fallback: Int32(bitPattern: 0xFFFFAA56))
        blue = at(6, fallback: Int32(bitPattern: 0xFF70CAFF))
    }

    var isLight: Bool {
        var r: CGFloat = 0
        var g: CGFloat = 0
        var b: CGFloat = 0
        var a: CGFloat = 0
        bg.getRed(&r, green: &g, blue: &b, alpha: &a)
        return (0.299 * r + 0.587 * g + 0.114 * b) > 0.55
    }
}

private final class LineNumberGutterView: UIView {
    weak var textView: JsonCodeTextView?
    var numberColor: UIColor = .secondaryLabel
    var separatorColor: UIColor = .separator

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        backgroundColor = .clear
        contentMode = .redraw
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func draw(_ rect: CGRect) {
        guard let tv = textView else { return }
        let lm = tv.layoutManager
        let tc = tv.textContainer

        let sepRect = CGRect(x: bounds.width - 1.0, y: 0, width: 1.0, height: bounds.height)
        separatorColor.setFill()
        UIRectFill(sepRect)

        let visibleContent = CGRect(
            x: 0,
            y: max(0, tv.contentOffset.y - tv.textContainerInset.top),
            width: max(1, tc.size.width),
            height: tv.bounds.height + 40
        )
        let glyphRange = lm.glyphRange(forBoundingRect: visibleContent, in: tc)
        let font = UIFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .right
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: numberColor,
            .paragraphStyle: paragraph,
        ]

        let starts = tv.lineStarts
        if tv.text.isEmpty {
            let y = tv.textContainerInset.top - tv.contentOffset.y + 2
            let drawRect = CGRect(x: 4, y: y, width: bounds.width - 12, height: 18)
            ("1" as NSString).draw(in: drawRect, withAttributes: attrs)
            return
        }

        lm.enumerateLineFragments(forGlyphRange: glyphRange) { lineRect, _, _, lineGlyphRange, _ in
            let charRange = lm.characterRange(forGlyphRange: lineGlyphRange, actualGlyphRange: nil)
            let lineIdx = tv.lineIndex(forUTF16Offset: charRange.location)
            guard lineIdx < starts.count, starts[lineIdx] == charRange.location else {
                return
            }
            let y = lineRect.minY + tv.textContainerInset.top - tv.contentOffset.y + 2
            let drawRect = CGRect(x: 4, y: y, width: self.bounds.width - 12, height: lineRect.height)
            ("\(lineIdx + 1)" as NSString).draw(in: drawRect, withAttributes: attrs)
        }

        if tv.text.hasSuffix("\n") {
            let extra = lm.extraLineFragmentRect
            if !extra.isEmpty {
                let y = extra.minY + tv.textContainerInset.top - tv.contentOffset.y + 2
                let drawRect = CGRect(x: 4, y: y, width: bounds.width - 12, height: extra.height)
                ("\(starts.count)" as NSString).draw(in: drawRect, withAttributes: attrs)
            }
        }
    }
}

final class JsonCodeTextView: UITextView {
    private let palette: EditorPalette
    private let isJson: Bool
    private var highlightWork: DispatchWorkItem?
    private(set) var lineStarts: [Int] = [0]
    var onGutterMetricsChanged: ((CGFloat) -> Void)?

    private let editorFont = UIFont.monospacedSystemFont(ofSize: 16, weight: .regular)

    init(palette: EditorPalette, isJson: Bool) {
        self.palette = palette
        self.isJson = isJson
        let storage = NSTextStorage()
        let manager = NSLayoutManager()
        let container = NSTextContainer(
            size: CGSize(width: 0, height: CGFloat.greatestFiniteMagnitude)
        )
        container.widthTracksTextView = true
        manager.addTextContainer(container)
        storage.addLayoutManager(manager)
        super.init(frame: .zero, textContainer: container)

        backgroundColor = palette.bg
        textColor = palette.fg
        tintColor = palette.accent
        font = editorFont
        autocorrectionType = .no
        autocapitalizationType = .none
        smartQuotesType = .no
        smartDashesType = .no
        smartInsertDeleteType = .no
        spellCheckingType = .no
        alwaysBounceVertical = true
        keyboardAppearance = palette.isLight ? .light : .dark
        textContainerInset = UIEdgeInsets(top: 12, left: isJson ? 46 : 12, bottom: 16, right: 12)
        typingAttributes = [
            .font: editorFont,
            .foregroundColor: palette.fg,
        ]
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    func rebuildLineStartsAndGutter() {
        let ns = (text ?? "") as NSString
        let len = ns.length
        var starts: [Int] = [0]
        starts.reserveCapacity(max(16, len / 32))
        var i = 0
        while i < len {
            if ns.character(at: i) == 10 { // '\n'
                starts.append(i + 1)
            }
            i += 1
        }
        lineStarts = starts
        if isJson {
            let digits = max(2, String(starts.count).count)
            let gutterW = CGFloat(digits) * 9.5 + 24.0
            if abs(textContainerInset.left - (gutterW + 8.0)) > 0.5 {
                textContainerInset.left = gutterW + 8.0
            }
            onGutterMetricsChanged?(gutterW)
        }
    }

    func lineIndex(forUTF16Offset offset: Int) -> Int {
        var lo = 0
        var hi = lineStarts.count - 1
        while lo < hi {
            let mid = (lo + hi + 1) >> 1
            if lineStarts[mid] <= offset {
                lo = mid
            } else {
                hi = mid - 1
            }
        }
        return lo
    }

    func scheduleHighlight(immediate: Bool = false) {
        rebuildLineStartsAndGutter()
        guard isJson else { return }
        highlightWork?.cancel()
        let task = DispatchWorkItem { [weak self] in
            self?.applyJsonHighlight()
        }
        highlightWork = task
        if immediate {
            task.perform()
        } else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.06, execute: task)
        }
    }

    private func applyJsonHighlight() {
        guard isJson, markedTextRange == nil else { return }
        let ns = (text ?? "") as NSString
        let len = ns.length
        guard len > 0, len <= 250_000 else { return }

        var chars = [unichar](repeating: 0, count: len)
        ns.getCharacters(&chars, range: NSRange(location: 0, length: len))

        let savedSelection = selectedRange
        let storage = textStorage
        storage.beginEditing()
        storage.addAttributes(
            [.font: editorFont, .foregroundColor: palette.fg],
            range: NSRange(location: 0, length: len)
        )

        var i = 0
        while i < len {
            let c = chars[i]
            if c == 34 { // '"'
                let start = i
                i += 1
                var escaped = false
                while i < len {
                    let ch = chars[i]
                    i += 1
                    if escaped {
                        escaped = false
                    } else if ch == 92 { // '\\'
                        escaped = true
                    } else if ch == 34 { // '"'
                        break
                    }
                }
                var look = i
                while look < len {
                    let w = chars[look]
                    if w == 32 || w == 9 || w == 10 || w == 13 {
                        look += 1
                    } else {
                        break
                    }
                }
                let isKey = look < len && chars[look] == 58 // ':'
                let color = isKey ? palette.accent : palette.green
                storage.addAttribute(
                    .foregroundColor,
                    value: color,
                    range: NSRange(location: start, length: i - start)
                )
            } else if (c >= 48 && c <= 57) || c == 45 { // 0-9 or '-'
                let start = i
                i += 1
                while i < len {
                    let ch = chars[i]
                    let isNum = (ch >= 48 && ch <= 57)
                        || ch == 46 || ch == 101 || ch == 69 || ch == 43 || ch == 45
                    if isNum {
                        i += 1
                    } else {
                        break
                    }
                }
                storage.addAttribute(
                    .foregroundColor,
                    value: palette.orange,
                    range: NSRange(location: start, length: i - start)
                )
            } else if (c >= 97 && c <= 122) || (c >= 65 && c <= 90) {
                let start = i
                i += 1
                while i < len {
                    let ch = chars[i]
                    if (ch >= 97 && ch <= 122) || (ch >= 65 && ch <= 90) {
                        i += 1
                    } else {
                        break
                    }
                }
                storage.addAttribute(
                    .foregroundColor,
                    value: palette.blue,
                    range: NSRange(location: start, length: i - start)
                )
            } else {
                i += 1
            }
        }

        storage.endEditing()
        selectedRange = savedSelection
        typingAttributes = [
            .font: editorFont,
            .foregroundColor: palette.fg,
        ]
    }
}

final class EditorViewController: UIViewController, UITextViewDelegate, UITextFieldDelegate {
    private let payload: EditorPayload
    private let palette: EditorPalette
    private let isJson: Bool
    private let onApply: (String) -> Void
    private let onCancel: () -> Void

    private var textField: UITextField?
    private var textView: JsonCodeTextView?
    private var gutterView: LineNumberGutterView?
    private var gutterWidthConstraint: NSLayoutConstraint?
    private var placeholderLabel: UILabel?
    private let errorBanner = UILabel()

    init(
        payload: EditorPayload,
        onApply: @escaping (String) -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.payload = payload
        self.palette = EditorPalette(colors: payload.colors)
        self.isJson = payload.multiline && payload.hint.contains("JSON")
        self.onApply = onApply
        self.onCancel = onCancel
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .fullScreen
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override var preferredStatusBarStyle: UIStatusBarStyle {
        palette.isLight ? .darkContent : .lightContent
    }

    override var keyCommands: [UIKeyCommand]? {
        [
            UIKeyCommand(
                input: "\r",
                modifierFlags: .command,
                action: #selector(handleApply)
            ),
            UIKeyCommand(
                input: UIKeyCommand.inputEscape,
                modifierFlags: [],
                action: #selector(handleCancel)
            ),
        ]
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        overrideUserInterfaceStyle = palette.isLight ? .light : .dark
        view.backgroundColor = palette.bg

        let topBar = buildToolbar()
        let titleLabel = UILabel()
        titleLabel.text = payload.hint.components(separatedBy: "\n").first ?? ""
        titleLabel.font = UIFont.systemFont(ofSize: 13, weight: .semibold)
        titleLabel.textColor = palette.dim
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        errorBanner.font = UIFont.systemFont(ofSize: 13, weight: .medium)
        errorBanner.textColor = palette.isLight
            ? UIColor(red: 0.71, green: 0.13, blue: 0.22, alpha: 1)
            : UIColor(red: 1.0, green: 0.47, blue: 0.52, alpha: 1)
        errorBanner.numberOfLines = 2
        errorBanner.isHidden = true
        errorBanner.translatesAutoresizingMaskIntoConstraints = false

        let headerStack = UIStackView(arrangedSubviews: [topBar, titleLabel, errorBanner])
        headerStack.axis = .vertical
        headerStack.spacing = 6
        headerStack.translatesAutoresizingMaskIntoConstraints = false

        let divider = UIView()
        divider.backgroundColor = palette.dim.withAlphaComponent(0.28)
        divider.translatesAutoresizingMaskIntoConstraints = false

        view.addSubview(headerStack)
        view.addSubview(divider)

        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            headerStack.topAnchor.constraint(equalTo: safe.topAnchor, constant: 8),
            headerStack.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 12),
            headerStack.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -12),
            divider.topAnchor.constraint(equalTo: headerStack.bottomAnchor, constant: 8),
            divider.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            divider.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            divider.heightAnchor.constraint(equalToConstant: 1),
        ])

        if payload.multiline {
            setupMultilineEditor(below: divider)
        } else {
            setupSingleLineEditor(below: divider)
        }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if let tv = textView {
            tv.becomeFirstResponder()
            let end = ((tv.text ?? "") as NSString).length
            tv.selectedRange = NSRange(location: end, length: 0)
        } else if let tf = textField {
            tf.becomeFirstResponder()
        }
    }

    private func buildToolbar() -> UIScrollView {
        let scroll = UIScrollView()
        scroll.showsHorizontalScrollIndicator = false
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.heightAnchor.constraint(equalToConstant: 40).isActive = true

        let row = UIStackView()
        row.axis = .horizontal
        row.spacing = 8
        row.alignment = .center
        row.translatesAutoresizingMaskIntoConstraints = false

        row.addArrangedSubview(makeActionButton("Batal", primary: false, action: #selector(handleCancel)))
        row.addArrangedSubview(makeActionButton("Undo", primary: false, action: #selector(handleUndo)))
        row.addArrangedSubview(makeActionButton("Redo", primary: false, action: #selector(handleRedo)))
        row.addArrangedSubview(makeActionButton("Pilih semua", primary: false, action: #selector(handleSelectAll)))
        row.addArrangedSubview(makeActionButton("Salin", primary: false, action: #selector(handleCopy)))
        row.addArrangedSubview(makeActionButton("Tempel", primary: false, action: #selector(handlePaste)))
        if isJson {
            row.addArrangedSubview(makeActionButton("Rapikan", primary: false, action: #selector(handleFormatJson)))
        }
        row.addArrangedSubview(makeActionButton("Selesai", primary: true, action: #selector(handleApply)))

        scroll.addSubview(row)
        NSLayoutConstraint.activate([
            row.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            row.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            row.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor),
            row.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor),
        ])
        return scroll
    }

    private func makeActionButton(_ title: String, primary: Bool, action: Selector) -> UIButton {
        var config = UIButton.Configuration.filled()
        config.title = title
        config.contentInsets = NSDirectionalEdgeInsets(top: 7, leading: 12, bottom: 7, trailing: 12)
        config.cornerStyle = .medium
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var out = incoming
            out.font = UIFont.systemFont(ofSize: 14, weight: primary ? .semibold : .medium)
            return out
        }
        if primary {
            config.baseBackgroundColor = palette.accent
            config.baseForegroundColor = palette.isLight ? .white : palette.bg
        } else {
            config.baseBackgroundColor = palette.dim.withAlphaComponent(palette.isLight ? 0.16 : 0.22)
            config.baseForegroundColor = palette.fg
        }
        let button = UIButton(configuration: config)
        button.addTarget(self, action: action, for: .touchUpInside)
        return button
    }

    private func setupSingleLineEditor(below divider: UIView) {
        let tf = UITextField()
        tf.delegate = self
        tf.text = payload.value
        tf.font = UIFont.monospacedSystemFont(ofSize: 17, weight: .regular)
        tf.textColor = palette.fg
        tf.tintColor = palette.accent
        tf.backgroundColor = palette.dim.withAlphaComponent(palette.isLight ? 0.10 : 0.14)
        tf.layer.cornerRadius = 10
        tf.layer.borderWidth = 1
        tf.layer.borderColor = palette.accent.withAlphaComponent(0.55).cgColor
        tf.autocorrectionType = .no
        tf.autocapitalizationType = .none
        tf.smartQuotesType = .no
        tf.smartDashesType = .no
        tf.spellCheckingType = .no
        tf.isSecureTextEntry = payload.password
        tf.clearButtonMode = .whileEditing
        tf.returnKeyType = .done
        tf.keyboardAppearance = palette.isLight ? .light : .dark
        tf.attributedPlaceholder = NSAttributedString(
            string: payload.hint,
            attributes: [.foregroundColor: palette.dim]
        )
        let leftPad = UIView(frame: CGRect(x: 0, y: 0, width: 12, height: 1))
        tf.leftView = leftPad
        tf.leftViewMode = .always
        tf.translatesAutoresizingMaskIntoConstraints = false

        view.addSubview(tf)
        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            tf.topAnchor.constraint(equalTo: divider.bottomAnchor, constant: 14),
            tf.leadingAnchor.constraint(equalTo: safe.leadingAnchor, constant: 12),
            tf.trailingAnchor.constraint(equalTo: safe.trailingAnchor, constant: -12),
            tf.heightAnchor.constraint(equalToConstant: 48),
        ])
        textField = tf
    }

    private func setupMultilineEditor(below divider: UIView) {
        let tv = JsonCodeTextView(palette: palette, isJson: isJson)
        tv.delegate = self
        tv.text = payload.value
        tv.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(tv)

        let safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([
            tv.topAnchor.constraint(equalTo: divider.bottomAnchor),
            tv.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
            tv.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
            tv.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
        ])

        if isJson {
            let gutter = LineNumberGutterView()
            gutter.textView = tv
            gutter.numberColor = palette.dim
            gutter.separatorColor = palette.dim.withAlphaComponent(0.22)
            gutter.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(gutter)
            let widthConstraint = gutter.widthAnchor.constraint(equalToConstant: 42)
            NSLayoutConstraint.activate([
                gutter.topAnchor.constraint(equalTo: tv.topAnchor),
                gutter.bottomAnchor.constraint(equalTo: tv.bottomAnchor),
                gutter.leadingAnchor.constraint(equalTo: tv.leadingAnchor),
                widthConstraint,
            ])
            gutterView = gutter
            gutterWidthConstraint = widthConstraint
            tv.onGutterMetricsChanged = { [weak self] width in
                self?.gutterWidthConstraint?.constant = width
                self?.gutterView?.setNeedsDisplay()
            }
        }

        let placeholder = UILabel()
        placeholder.text = payload.hint
        placeholder.font = UIFont.monospacedSystemFont(ofSize: 15, weight: .regular)
        placeholder.textColor = palette.dim
        placeholder.numberOfLines = 0
        placeholder.isHidden = !payload.value.isEmpty
        placeholder.translatesAutoresizingMaskIntoConstraints = false
        tv.addSubview(placeholder)
        NSLayoutConstraint.activate([
            placeholder.topAnchor.constraint(equalTo: tv.topAnchor, constant: 12),
            placeholder.leadingAnchor.constraint(
                equalTo: tv.leadingAnchor,
                constant: isJson ? 56 : 16
            ),
            placeholder.widthAnchor.constraint(
                lessThanOrEqualTo: view.widthAnchor,
                constant: -(isJson ? 80 : 40)
            ),
        ])
        placeholderLabel = placeholder
        textView = tv

        tv.scheduleHighlight(immediate: true)
        gutterView?.setNeedsDisplay()
    }

    private func currentText() -> String {
        if let tv = textView {
            return tv.text ?? ""
        }
        return textField?.text ?? ""
    }

    private func showError(_ message: String?) {
        if let message, !message.isEmpty {
            errorBanner.text = message
            errorBanner.isHidden = false
        } else {
            errorBanner.text = nil
            errorBanner.isHidden = true
        }
    }

    @objc private func handleCancel() {
        view.endEditing(true)
        dismiss(animated: true) { [onCancel] in
            onCancel()
        }
    }

    @objc private func handleApply() {
        let value = currentText()
        view.endEditing(true)
        dismiss(animated: true) { [onApply] in
            onApply(value)
        }
    }

    @objc private func handleUndo() {
        if let tv = textView {
            tv.undoManager?.undo()
            tv.scheduleHighlight()
            gutterView?.setNeedsDisplay()
        } else {
            textField?.undoManager?.undo()
        }
    }

    @objc private func handleRedo() {
        if let tv = textView {
            tv.undoManager?.redo()
            tv.scheduleHighlight()
            gutterView?.setNeedsDisplay()
        } else {
            textField?.undoManager?.redo()
        }
    }

    @objc private func handleSelectAll() {
        if let tv = textView {
            tv.becomeFirstResponder()
            tv.selectAll(nil)
        } else if let tf = textField {
            tf.becomeFirstResponder()
            tf.selectAll(nil)
        }
    }

    @objc private func handleCopy() {
        var selected = ""
        if let tv = textView {
            if let range = tv.selectedTextRange, !range.isEmpty, let s = tv.text(in: range) {
                selected = s
            } else {
                selected = tv.text ?? ""
            }
        } else if let tf = textField {
            if let range = tf.selectedTextRange, !range.isEmpty, let s = tf.text(in: range) {
                selected = s
            } else {
                selected = tf.text ?? ""
            }
        }
        guard !selected.isEmpty else { return }
        if selected.count > 300_000 {
            showError("Pilih bagian lebih kecil untuk disalin.")
            return
        }
        showError(nil)
        if payload.password {
            UIPasteboard.general.setItems(
                [[UTType.utf8PlainText.identifier: selected]],
                options: [.localOnly: true]
            )
        } else {
            UIPasteboard.general.string = selected
        }
    }

    @objc private func handlePaste() {
        guard let clip = UIPasteboard.general.string else { return }
        showError(nil)
        if let tv = textView {
            tv.becomeFirstResponder()
            if let range = tv.selectedTextRange {
                tv.replace(range, withText: clip)
            } else {
                tv.insertText(clip)
            }
            placeholderLabel?.isHidden = !(tv.text ?? "").isEmpty
            tv.scheduleHighlight()
            gutterView?.setNeedsDisplay()
        } else if let tf = textField {
            tf.becomeFirstResponder()
            let clean = clip.replacingOccurrences(of: "\r", with: "").replacingOccurrences(of: "\n", with: " ")
            if let range = tf.selectedTextRange {
                tf.replace(range, withText: clean)
            } else {
                tf.insertText(clean)
            }
        }
    }

    @objc private func handleFormatJson() {
        guard let tv = textView else { return }
        let original = tv.text ?? ""
        showError(nil)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let result: String? = original.withCString { cstr in
                guard let ptr = reqkit_format_json(cstr) else { return nil }
                defer { reqkit_free(ptr) }
                return String(cString: ptr)
            }
            DispatchQueue.main.async {
                guard let self, let tv = self.textView, tv.text == original else { return }
                guard let result else {
                    self.showError("Format JSON gagal")
                    return
                }
                if result.hasPrefix("!") {
                    self.showError(String(result.dropFirst()))
                    return
                }
                if result != original {
                    let wasAtEnd = tv.selectedRange.location + tv.selectedRange.length >= (original as NSString).length
                    if let fullRange = tv.textRange(from: tv.beginningOfDocument, to: tv.endOfDocument) {
                        tv.replace(fullRange, withText: result)
                    } else {
                        tv.text = result
                    }
                    let newEnd = (result as NSString).length
                    tv.selectedRange = NSRange(location: wasAtEnd ? newEnd : 0, length: 0)
                    self.placeholderLabel?.isHidden = !result.isEmpty
                    tv.scheduleHighlight(immediate: true)
                    self.gutterView?.setNeedsDisplay()
                }
            }
        }
    }

    func textViewDidChange(_ textView: UITextView) {
        placeholderLabel?.isHidden = !(textView.text ?? "").isEmpty
        showError(nil)
        self.textView?.scheduleHighlight()
        gutterView?.setNeedsDisplay()
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        gutterView?.setNeedsDisplay()
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        handleApply()
        return false
    }
}
