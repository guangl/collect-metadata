import Foundation

struct Candidate: Codable, Hashable {
    let provider, id, title: String
    let year: Int?
    var label: String { [title, year.map(String.init), provider].compactMap { $0 }.joined(separator: " · ") }
}

struct FolderPreview: Decodable {
    struct Work: Decodable {
        let query: String
        let source_files: [String]
    }
    let works: [Work]
    let files, skipped: Int
}

struct Library: Decodable {
    struct Work: Decodable {
        let id, kind, title: String
    }
    let id, name: String
    let works: [Work]
}

struct Outcome: Decodable {
    struct Output: Decodable { let directory, message: String? }
    let stage: String
    let message: String?
    let candidates: [Candidate]?
    let output: Output?
}

struct EngineRequest: Encodable {
    let action: String
    var folder: String? = nil
    var paths: [String]? = nil
    var directory: String? = nil
    var candidate: Candidate? = nil
    var server: String? = nil
    var id: String? = nil
    var scope: String? = nil
}

private struct Reply<T: Decodable>: Decodable {
    let data: T?
    let error: String?
}

struct EngineError: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

func callEngine<T: Decodable>(_ request: EngineRequest, as: T.Type) async throws -> T {
    try await Task.detached(priority: .userInitiated) {
        let process = Process(), input = Pipe(), output = Pipe()
        guard let helper = Bundle.main.url(forAuxiliaryExecutable: "collect-metadata-engine") else {
            throw EngineError("找不到随应用提供的本地刮削引擎。")
        }
        process.executableURL = helper
        process.standardInput = input
        process.standardOutput = output
        let payload = try JSONEncoder().encode(request)
        try process.run()
        try input.fileHandleForWriting.write(contentsOf: payload)
        try input.fileHandleForWriting.close()
        let bytes = try output.fileHandleForReading.readToEnd() ?? Data()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw EngineError("本地引擎已退出。") }
        let reply = try JSONDecoder().decode(Reply<T>.self, from: bytes)
        if let error = reply.error { throw EngineError(error) }
        guard let data = reply.data else { throw EngineError("服务尚未配置 Emby。") }
        return data
    }.value
}
