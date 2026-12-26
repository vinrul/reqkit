import GLKit
import OpenGLES
import SwiftUI
import UIKit

@main
struct ReqKitApp: App {
    var body: some Scene {
        WindowGroup {
            Surface().preferredColorScheme(.dark)
        }
    }
}

struct Surface: UIViewRepresentable {
    func makeUIView(context: Context) -> ReqKitView {
        let view = ReqKitView(frame: .zero, context: EAGLContext(api: .openGLES3)!)
        view.enableSetNeedsDisplay = true
        view.drawableColorFormat = .RGBA8888
        view.isMultipleTouchEnabled = false
        return view
    }

    func updateUIView(_ view: ReqKitView, context: Context) {
        view.setNeedsDisplay()
    }

    static func dismantleUIView(_ view: ReqKitView, coordinator: ()) {
        EAGLContext.setCurrent(view.context)
        reqkit_stop()
        EAGLContext.setCurrent(nil)
    }
}

final class ReqKitView: GLKView, UIKeyInput {
    private var started = false
    private var failed = false

    override var canBecomeFirstResponder: Bool { true }
    var hasText: Bool { true }
    var autocorrectionType: UITextAutocorrectionType = .no
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var smartQuotesType: UITextSmartQuotesType = .no
    var smartDashesType: UITextSmartDashesType = .no

    override var keyCommands: [UIKeyCommand]? {
        [
            UIKeyCommand(input: "v", modifierFlags: .command, action: #selector(pasteText)),
            UIKeyCommand(input: "a", modifierFlags: .command, action: #selector(selectText)),
            UIKeyCommand(input: "c", modifierFlags: .command, action: #selector(copyText)),
        ]
    }

    @objc private func pasteText() {
        if let s = UIPasteboard.general.string {
            send(4, s)
        }
    }

    @objc private func selectText() {
        send(17)
    }

    @objc private func copyText() {
        send(5)
    }

    private func send(_ kind: Int32, _ text: String = "") {
        text.withCString { reqkit_input(kind, 0, 0, $0) }
        setNeedsDisplay()
    }

    func insertText(_ text: String) {
        if text == "\n" {
            send(11)
        } else {
            send(3, text)
        }
    }

    func deleteBackward() {
        send(10)
    }

    private func touch(_ touches: Set<UITouch>, _ kind: Int32) {
        guard let p = touches.first?.location(in: self) else { return }
        reqkit_input(kind, Float(p.x), Float(p.y), nil)
        setNeedsDisplay()
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        touch(touches, 0)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        touch(touches, 1)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        touch(touches, 2)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        touch(touches, 2)
    }

    override func draw(_ rect: CGRect) {
        guard !failed, drawableWidth > 0, drawableHeight > 0 else { return }
        if !started {
            let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
                .appendingPathComponent("ReqKit", isDirectory: true)
            if let error = dir.path.withCString({ reqkit_start($0) }) {
                let label = UILabel(frame: bounds)
                label.numberOfLines = 0
                label.text = String(cString: error)
                reqkit_free(error)
                failed = true
                addSubview(label)
                return
            }
            started = true
        }

        let flags = reqkit_draw(Int32(drawableWidth), Int32(drawableHeight), Float(contentScaleFactor))
        if flags & 2 != 0, let s = reqkit_clipboard() {
            UIPasteboard.general.string = String(cString: s)
            reqkit_free(s)
        }

        DispatchQueue.main.async { [weak self] in
            guard let view = self else { return }
            if flags & 1 != 0 {
                if !view.isFirstResponder {
                    view.becomeFirstResponder()
                }
            } else if view.isFirstResponder {
                view.resignFirstResponder()
            }
            if flags & 4 != 0 {
                view.send(7, UIPasteboard.general.string ?? "")
            }
        }

        if flags & 8 != 0 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.025) { [weak self] in
                self?.setNeedsDisplay()
            }
        }
    }
}
