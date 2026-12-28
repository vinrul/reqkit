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
    private weak var activeEditor: UIViewController?

    private lazy var documents = DocumentCoordinator(
        onDocumentBytes: { [weak self] data, folder in
            guard let self else { return }
            if data.isEmpty {
                reqkit_read_document(nil, 0, folder)
            } else {
                data.withUnsafeBytes { buf in
                    reqkit_read_document(
                        buf.bindMemory(to: UInt8.self).baseAddress,
                        data.count,
                        folder
                    )
                }
            }
            self.setNeedsDisplay()
        },
        onDocumentStatus: { [weak self] status, text in
            self?.send(status, text)
        },
        onPicked: { [weak self] name, mime, data in
            guard let self else { return }
            if let name {
                if let data {
                    let mimeType = mime ?? "application/octet-stream"
                    name.withCString { cName in
                        mimeType.withCString { cMime in
                            if data.isEmpty {
                                var empty: UInt8 = 0
                                withUnsafePointer(to: &empty) { ptr in
                                    reqkit_picked(cName, cMime, ptr, 0)
                                }
                            } else {
                                data.withUnsafeBytes { buf in
                                    reqkit_picked(
                                        cName,
                                        cMime,
                                        buf.bindMemory(to: UInt8.self).baseAddress,
                                        data.count
                                    )
                                }
                            }
                        }
                    }
                } else {
                    name.withCString { cErr in
                        reqkit_picked(cErr, nil, nil, 0)
                    }
                }
            } else {
                reqkit_picked(nil, nil, nil, 0)
            }
            self.setNeedsDisplay()
        }
    )

    override var canBecomeFirstResponder: Bool { activeEditor == nil }
    var hasText: Bool { true }
    var autocorrectionType: UITextAutocorrectionType = .no
    var autocapitalizationType: UITextAutocapitalizationType = .none
    var smartQuotesType: UITextSmartQuotesType = .no
    var smartDashesType: UITextSmartDashesType = .no

    override var keyCommands: [UIKeyCommand]? {
        guard activeEditor == nil else { return nil }
        return [
            UIKeyCommand(input: "v", modifierFlags: .command, action: #selector(pasteText)),
            UIKeyCommand(input: "a", modifierFlags: .command, action: #selector(selectText)),
            UIKeyCommand(input: "c", modifierFlags: .command, action: #selector(copyText)),
            UIKeyCommand(input: "k", modifierFlags: .command, action: #selector(openCommands)),
            UIKeyCommand(input: "z", modifierFlags: .command, action: #selector(undoEdit)),
            UIKeyCommand(input: "z", modifierFlags: [.command, .shift], action: #selector(redoEdit)),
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

    @objc private func openCommands() {
        send(25)
    }

    @objc private func undoEdit() {
        send(26)
    }

    @objc private func redoEdit() {
        send(27)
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

    private func topViewController() -> UIViewController? {
        var controller = window?.rootViewController
        while let presented = controller?.presentedViewController {
            controller = presented
        }
        return controller
    }

    private func openNativeEditor(json: String) {
        guard activeEditor == nil,
              let presenter = topViewController(),
              let raw = json.data(using: .utf8),
              let payload = try? JSONDecoder().decode(EditorPayload.self, from: raw)
        else {
            return
        }
        if isFirstResponder {
            resignFirstResponder()
        }
        let sheet = EditorViewController(
            payload: payload,
            onApply: { [weak self] value in
                self?.activeEditor = nil
                self?.send(20, value)
            },
            onCancel: { [weak self] in
                self?.activeEditor = nil
                self?.setNeedsDisplay()
            }
        )
        activeEditor = sheet
        presenter.present(sheet, animated: true)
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

        var pendingEditor: String? = nil
        if flags & 16 != 0, let ptr = reqkit_editor() {
            pendingEditor = String(cString: ptr)
            reqkit_free(ptr)
        }

        var pendingExport: (String, Data)? = nil
        if flags & 256 != 0 {
            var namePtr: UnsafeMutablePointer<CChar>? = nil
            var dataPtr: UnsafeMutablePointer<UInt8>? = nil
            var dataLen: Int = 0
            if reqkit_take_export(&namePtr, &dataPtr, &dataLen) {
                let name = namePtr.map { String(cString: $0) } ?? "export.json"
                let data: Data
                if let ptr = dataPtr, dataLen > 0 {
                    data = Data(bytes: ptr, count: dataLen)
                } else {
                    data = Data()
                }
                reqkit_free(namePtr)
                reqkit_free_bytes(dataPtr, dataLen)
                pendingExport = (name, data)
            } else {
                send(22, "No export data available.")
            }
        }

        DispatchQueue.main.async { [weak self] in
            guard let view = self else { return }
            if let json = pendingEditor {
                view.openNativeEditor(json: json)
            } else if flags & 64 != 0 {
                view.documents.openDocument(folder: false, from: view.topViewController())
            } else if flags & 128 != 0 {
                view.documents.openDocument(folder: true, from: view.topViewController())
            } else if let (name, data) = pendingExport {
                view.documents.exportDocument(name: name, data: data, from: view.topViewController())
            } else if flags & 32 != 0 {
                view.documents.pickAttachment(from: view.topViewController())
            }

            if view.activeEditor == nil {
                if flags & 1 != 0 {
                    if !view.isFirstResponder {
                        view.becomeFirstResponder()
                    }
                } else if view.isFirstResponder {
                    view.resignFirstResponder()
                }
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
