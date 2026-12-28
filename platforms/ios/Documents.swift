import UIKit
import UniformTypeIdentifiers

final class DocumentCoordinator: NSObject, UIDocumentPickerDelegate {
    private enum Mode {
        case importFile
        case importFolder
        case exportFile(URL)
        case pickAttachment
    }

    private enum StorageError: Error {
        case tooLarge
        case invalidEncoding
        case unreadable
    }

    private static let maxBytes = 10 * 1024 * 1024
    private static let maxEntries = 2000
    private static let maxDepth = 40

    private var mode: Mode?
    private let onDocumentBytes: (Data, Bool) -> Void
    private let onDocumentStatus: (Int32, String) -> Void
    private let onPicked: (String?, String?, Data?) -> Void

    init(
        onDocumentBytes: @escaping (Data, Bool) -> Void,
        onDocumentStatus: @escaping (Int32, String) -> Void,
        onPicked: @escaping (String?, String?, Data?) -> Void
    ) {
        self.onDocumentBytes = onDocumentBytes
        self.onDocumentStatus = onDocumentStatus
        self.onPicked = onPicked
    }

    func openDocument(folder: Bool, from presenter: UIViewController?) {
        guard let presenter else {
            onDocumentStatus(22, "Document picker is unavailable.")
            return
        }
        let types: [UTType] = folder ? [.folder] : [.item]
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: types, asCopy: false)
        picker.delegate = self
        picker.allowsMultipleSelection = false
        mode = folder ? .importFolder : .importFile
        presenter.present(picker, animated: true)
    }

    func pickAttachment(from presenter: UIViewController?) {
        guard let presenter else {
            onPicked("File picker is unavailable.", nil, nil)
            return
        }
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: false)
        picker.delegate = self
        picker.allowsMultipleSelection = false
        mode = .pickAttachment
        presenter.present(picker, animated: true)
    }

    func exportDocument(name: String, data: Data, from presenter: UIViewController?) {
        guard let presenter else {
            onDocumentStatus(22, "Unable to open export destination.")
            return
        }
        let safeName = name
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "\\", with: "_")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let fileName = safeName.isEmpty ? "reqkit-export.json" : safeName
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("reqkit-export-\(UUID().uuidString)", isDirectory: true)
        let tempFile = tempDir.appendingPathComponent(fileName)
        do {
            try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
            try data.write(to: tempFile, options: .atomic)
        } catch {
            try? FileManager.default.removeItem(at: tempDir)
            onDocumentStatus(22, "Failed to prepare export file.")
            return
        }

        let picker = UIDocumentPickerViewController(forExporting: [tempFile], asCopy: true)
        picker.delegate = self
        mode = .exportFile(tempDir)
        presenter.present(picker, animated: true)
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        guard let active = mode else { return }
        mode = nil
        switch active {
        case .pickAttachment:
            onPicked(nil, nil, nil)
        case .exportFile(let tempDir):
            try? FileManager.default.removeItem(at: tempDir)
            onDocumentStatus(24, "")
        case .importFile, .importFolder:
            onDocumentStatus(24, "")
        }
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let active = mode else { return }
        mode = nil
        switch active {
        case .exportFile(let tempDir):
            try? FileManager.default.removeItem(at: tempDir)
            onDocumentStatus(23, "")
        case .importFile:
            guard let url = urls.first else {
                onDocumentStatus(24, "")
                return
            }
            readSingleDocument(url: url)
        case .importFolder:
            guard let url = urls.first else {
                onDocumentStatus(24, "")
                return
            }
            readBrunoFolder(url: url)
        case .pickAttachment:
            guard let url = urls.first else {
                onPicked(nil, nil, nil)
                return
            }
            readAttachment(url: url)
        }
    }

    private func readSingleDocument(url: URL) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let self else { return }
            let accessed = url.startAccessingSecurityScopedResource()
            defer {
                if accessed {
                    url.stopAccessingSecurityScopedResource()
                }
            }
            do {
                let data = try Self.readCapped(url: url, limit: Self.maxBytes)
                DispatchQueue.main.async {
                    self.onDocumentBytes(data, false)
                }
            } catch StorageError.tooLarge {
                DispatchQueue.main.async {
                    self.onDocumentStatus(22, "Import limit is 10 MiB, 2,000 entries, and 40 folder levels.")
                }
            } catch {
                DispatchQueue.main.async {
                    self.onDocumentStatus(
                        22,
                        "Failed to read document. Ensure the file is valid UTF-8 and accessible."
                    )
                }
            }
        }
    }

    private func readBrunoFolder(url: URL) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let self else { return }
            let accessed = url.startAccessingSecurityScopedResource()
            defer {
                if accessed {
                    url.stopAccessingSecurityScopedResource()
                }
            }
            do {
                var files: [String: String] = [:]
                var remaining = Self.maxBytes
                var entries = 0
                try Self.walkFolder(
                    url: url,
                    prefix: "",
                    depth: 0,
                    files: &files,
                    remaining: &remaining,
                    entries: &entries
                )
                let payload = try JSONSerialization.data(withJSONObject: files, options: [])
                DispatchQueue.main.async {
                    self.onDocumentBytes(payload, true)
                }
            } catch StorageError.tooLarge {
                DispatchQueue.main.async {
                    self.onDocumentStatus(22, "Import limit is 10 MiB, 2,000 entries, and 40 folder levels.")
                }
            } catch {
                DispatchQueue.main.async {
                    self.onDocumentStatus(
                        22,
                        "Failed to read document. Ensure the file is valid UTF-8 and accessible."
                    )
                }
            }
        }
    }

    private func readAttachment(url: URL) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let self else { return }
            let accessed = url.startAccessingSecurityScopedResource()
            defer {
                if accessed {
                    url.stopAccessingSecurityScopedResource()
                }
            }
            do {
                let data = try Self.readCapped(url: url, limit: Self.maxBytes)
                let name = url.lastPathComponent.isEmpty ? "file" : url.lastPathComponent
                let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType
                    ?? "application/octet-stream"
                DispatchQueue.main.async {
                    self.onPicked(name, mime, data)
                }
            } catch StorageError.tooLarge {
                DispatchQueue.main.async {
                    self.onPicked("File size exceeds 10 MiB.", nil, nil)
                }
            } catch {
                DispatchQueue.main.async {
                    self.onPicked("Unable to read file. Please select it again.", nil, nil)
                }
            }
        }
    }

    private static func readCapped(url: URL, limit: Int) throws -> Data {
        let values = try? url.resourceValues(forKeys: [.fileSizeKey])
        if let size = values?.fileSize, size > limit {
            throw StorageError.tooLarge
        }
        guard let stream = InputStream(url: url) else {
            throw StorageError.unreadable
        }
        stream.open()
        defer { stream.close() }

        var out = Data()
        var buffer = [UInt8](repeating: 0, count: 32_768)
        while true {
            let n = stream.read(&buffer, maxLength: buffer.count)
            if n < 0 {
                throw StorageError.unreadable
            }
            if n == 0 {
                break
            }
            if out.count + n > limit {
                throw StorageError.tooLarge
            }
            out.append(buffer, count: n)
        }
        return out
    }

    private static func walkFolder(
        url: URL,
        prefix: String,
        depth: Int,
        files: inout [String: String],
        remaining: inout Int,
        entries: inout Int
    ) throws {
        if depth > maxDepth {
            throw StorageError.tooLarge
        }
        let items = try FileManager.default.contentsOfDirectory(
            at: url,
            includingPropertiesForKeys: [.isDirectoryKey, .nameKey],
            options: []
        )
        for item in items {
            entries += 1
            if entries > maxEntries {
                throw StorageError.tooLarge
            }
            let name = item.lastPathComponent
            if name.isEmpty
                || name.contains("/")
                || name.contains("\\")
                || name.hasPrefix(".")
                || name == "node_modules"
            {
                continue
            }
            let path = prefix + name
            let isDir = (try? item.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
            if isDir {
                try walkFolder(
                    url: item,
                    prefix: path + "/",
                    depth: depth + 1,
                    files: &files,
                    remaining: &remaining,
                    entries: &entries
                )
                continue
            }
            let lower = name.lowercased()
            if lower != "bruno.json"
                && !lower.hasSuffix(".bru")
                && !lower.hasSuffix(".yaml")
                && !lower.hasSuffix(".yml")
            {
                continue
            }
            let data = try readCapped(url: item, limit: remaining)
            remaining -= data.count
            guard let text = String(data: data, encoding: .utf8) else {
                throw StorageError.invalidEncoding
            }
            files[path] = text
        }
    }
}
