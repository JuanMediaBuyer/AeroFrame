// SPDX-License-Identifier: GPL-3.0-or-later
import SwiftUI
import UniformTypeIdentifiers

let root = Bundle.main.bundleURL.deletingLastPathComponent()
let fm = FileManager.default
let logs = root.appendingPathComponent("bench-logs")
let shaderAdvice = """
The first start translates the game’s shaders for this Mac. Expect a black screen for a minute, then 1 to 15 FPS for ten minutes or more, with water, effects or objects missing.

When the counter at the top left says 0 shaders left, quit the game and start it again. Later starts read the finished shaders and run at normal speed.
"""

@MainActor
final class Session: ObservableObject {
    private let defaults: UserDefaults
    let profile: LaunchProfile
    @Published var settings: Settings {
        didSet {
            defaults.set(try? JSONEncoder().encode(settings), forKey: profile.key)
            if settings.wineArm64 != oldValue.wineArm64 { findComponents() }
        }
    }
    @Published var running = false
    @Published var settingUp = false
    @Published var dmg: URL?
    @Published var arm64Dmg: URL?
    @Published var arm64Loader: URL?
    @Published var arm64Profile: URL?
    @Published var status = "Idle"
    @Published var output = ""
    @Published var error: String?
    @Published var log: URL?
    private var task: Process?
    private var temporary = false
    private var timer: Timer?

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        do {
            let preset = ProcessInfo.processInfo.environment["WM_LAUNCHER_PRESET"]
            if let preset {
                profile = try LaunchProfile(path: preset)
            } else {
                let mac = LaunchProfile.macName(root: root)
                profile = LaunchProfile(aeroframe: mac, earlier: LaunchProfile.earlier(mac: mac, defaults: defaults))
            }
        } catch {
            FileHandle.standardError.write(Data("Cannot open launcher preset. Check its path and settings.\n".utf8))
            exit(EXIT_FAILURE)
        }
        settings = profile.restore(defaults.data(forKey: profile.key))
        if !profile.external { profileLines = profile.mac.map { LaunchPlan.lines(root: root, base: $0) } ?? [:] }
        findComponents()
        // Bring the Wine prefixes' saves and controls into the saves folder before the Controls page reads them.
        if savesShared { SavesFolder.run(root: root, ["prepare"], environment: launchEnvironment) }
        savesFolder = SavesFolder.current(environment: launchEnvironment)
    }

    private var profileLines: [GameProfile: [String: String]] = [:]
    /// What is installed decides what the profiles ask for: looked at when the app opens and after each setup step.
    func findComponents() {
        guard !profile.external else { return }
        Settings.plan = LaunchPlan(tuned: profile.mac != nil, fsrInstalled: Settings.fsrInstalled(root: root, arm64: settings.wineArm64),
                                   fsrNative: Settings.fsrNative, redstoneInstalled: Settings.redstoneInstalled(), neuralReady: neuralReady, lines: profileLines)
        objectWillChange.send()
    }
    /// The Neural Engine's networks passed their test at the output size chosen (tools/macos/redstone/neural.sh).
    var neuralSize: String { settings.redstoneFits ? settings.output : "1920x1080" }
    var neuralReady: Bool {
        fm.fileExists(atPath: NSHomeDirectory() + "/Library/Application Support/WinMac/redstone/neural/" + neuralSize)
    }

    /// The newest kept log, or this session's.
    var lastLog: URL? { log ?? newest { _ in true } }
    /// The same of a start of the game, by the line every start writes.
    var lastGameLog: URL? {
        func played(_ file: URL) -> Bool {
            guard let data = try? Data(contentsOf: file, options: .mappedIfSafe) else { return false }
            return !Benchmark.lines(data, with: "metal frame summary", most: 1).isEmpty
        }
        if let log, !settingUp, played(log) { return log }
        return newest(played)
    }
    private func newest(_ fits: (URL) -> Bool) -> URL? {
        let files = (try? fm.contentsOfDirectory(at: logs, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        func date(_ url: URL) -> Date { (try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast }
        return files.filter { $0.pathExtension == "log" }.sorted { date($0) > date($1) }.prefix(12).first(where: fits)
    }

    @Published var savesFolder = SavesFolder.current()
    private var launchEnvironment: [String: String] { settings.process(root: root).environment ?? [:] }
    /// False when WINMAC_SAVES_FOLDER=0, WINMAC_DATA_DIR or data_dir in winmac.toml keep saves elsewhere.
    var savesShared: Bool { SavesFolder.used(by: launchEnvironment, root: root) }
    var savesDefault: Bool {
        savesFolder.resolvingSymlinksInPath() == SavesFolder.defaultFolder(environment: launchEnvironment).resolvingSymlinksInPath()
    }

    /// Copies the saves folder into one the player picks (tools/macos/saves-folder.sh set) and uses it from then on.
    func chooseSavesFolder() {
        guard !running else { return }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Use This Folder"
        panel.message = "Your saves, in-game settings and controls are copied here. The current folder is left as it is."
        guard panel.runModal() == .OK, let url = panel.url?.resolvingSymlinksInPath() else { return }
        moveSaves(["set", url.path])
    }

    func resetSavesFolder() {
        guard !running else { return }
        moveSaves(["reset"])
    }

    private func moveSaves(_ arguments: [String]) {
        if let problem = SavesFolder.run(root: root, arguments, environment: launchEnvironment) {
            error = "Your saves stay where they were.\n\n" + problem
        }
        savesFolder = SavesFolder.current(environment: launchEnvironment)
    }

    var checks: [(String, Bool)] {
        let list = [
            ("AeroFrame source folder", "setup.sh"),
            ("Launch scripts", "tools/macos/repro-native.sh"),
            ("CrossOver Wine", "target/wine-cx/bin/wine"),
            ("Game Porting Toolkit components", "target/wine-cx/lib/external/D3DMetal.framework"),
            ("Native Metal bridge", "target/metal/x86_64-windows/winmac_metal.dll")
        ]
        return list.map { ($0.0, fm.fileExists(atPath: root.appendingPathComponent($0.1).path)) }
    }

    var arm64Installed: Bool { Settings.arm64Installed(root: root) }
    var arm64CrossArch: Bool { Settings.arm64CrossArchInstalled(root: root) }

    var needsSetup: Bool { settings.wineArm64 ? !arm64Installed : checks.contains { !$0.1 } }

    func choose(_ kind: String) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = kind == "folder"
        panel.canChooseFiles = !panel.canChooseDirectories
        if kind == "loader" {
            panel.allowedContentTypes = [.applicationBundle, .zip]
            panel.treatsFilePackagesAsDirectories = false
        } else if panel.canChooseFiles {
            let ext = kind == "arm64dmg" ? "dmg" : kind
            panel.allowedContentTypes = [UTType(filenameExtension: ext) ?? .data]
        }
        guard panel.runModal() == .OK, let url = panel.url?.resolvingSymlinksInPath() else { return }
        switch kind {
        case "dmg": dmg = url
        case "arm64dmg": arm64Dmg = url
        case "loader": arm64Loader = url
        case "provisionprofile": arm64Profile = url
        case "folder": settings.folder = url.path
        case "toml": settings.profile = url.path
        default:
            settings.exe = url.path
            settings.folder = url.deletingLastPathComponent().path
        }
    }

    func refresh() {
        guard let log, let file = try? FileHandle(forReadingFrom: log) else { return }
        defer { try? file.close() }
        guard let end = try? file.seekToEnd() else { return }
        try? file.seek(toOffset: end > 12000 ? end - 12000 : 0)
        if let data = try? file.read(upToCount: 12000) {
            let tail = String(decoding: data, as: UTF8.self)
            if output != tail { output = tail }
        }
    }

    func cleanUp() {
        if temporary, !running, let log { try? fm.removeItem(at: log) }
    }

    func start(prepareRecent: Bool = false, prewarmMode: String? = nil) {
        guard !running else { return }
        if let issue = settings.problem(root: root) { error = issue; return }
        if needsSetup { error = "Missing components. Open Support → Setup."; return }
        run(settings.process(root: root, prepareRecent: prepareRecent, prewarmMode: prewarmMode), setup: false)
    }

    func setup() {
        guard !running else { return }
        run(Settings.setupProcess(root: root, dmg: dmg), setup: true)
    }

    var fsrInstalled: Bool { Settings.fsrInstalled(root: root, arm64: settings.wineArm64) }
    var fsrReducedGrid: Bool { Settings.fsrReducedGrid(root: root) }

    /// The optional FSR 4 upscaler, from the Setup page. Its log is kept in bench-logs like setup's.
    func installFSR() {
        guard !running else { return }
        run(Settings.fsrProcess(root: root), setup: true)
    }

    /// AMD Redstone, or its networks for the Neural Engine. Its log is kept in bench-logs like setup's.
    func installRedstone(neural: Bool = false) {
        guard !running else { return }
        run(Settings.redstoneProcess(root: root, neural: neural ? neuralSize : nil), setup: true)
    }

    /// The optional Native ARM64 Wine runtime, from the Setup page. Its log is kept in bench-logs like setup's.
    func installARM64() {
        guard !running else { return }
        run(Settings.arm64SetupProcess(root: root, dmg: arm64Dmg ?? dmg, signedLoader: arm64Loader, profile: arm64Profile), setup: true)
    }

    private func run(_ p: Process, setup: Bool) {
        cleanUp()
        do {
            temporary = !setup && !settings.keepLog
            let dir = temporary ? fm.temporaryDirectory : logs
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
            let file = dir.appendingPathComponent("aeroframe-\(setup ? "setup" : "session")-\(UUID().uuidString.prefix(8)).log")
            try Data().write(to: file, options: .withoutOverwriting)
            log = file
            let writer = try FileHandle(forWritingTo: file)
            defer { try? writer.close() }
            p.standardOutput = writer
            p.standardError = writer
            p.standardInput = FileHandle.nullDevice
            p.terminationHandler = { [weak self] proc in
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.timer?.invalidate()
                    self.refresh()
                    self.running = false
                    self.task = nil
                    self.settingUp = false
                    self.findComponents()
                    self.status = proc.terminationStatus == 0 ? (setup ? "Setup complete" : "Session ended") : "Exit code \(proc.terminationStatus)"
                    if proc.terminationStatus != 0 { self.error = (setup ? "This step stopped before it was done." : "The game stopped unexpectedly.") + " Open Logs for details.\n\n" + String(self.output.suffix(450)) }
                }
            }
            try p.run()
            task = p
            output = ""
            running = true
            settingUp = setup
            status = setup ? "Setting up" : "Running"
            timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
                Task { @MainActor in
                    // Nothing to show while the game has the screen.
                    if NSApp.isActive { self?.refresh() }
                }
            }
        } catch { self.error = error.localizedDescription }
    }
}
