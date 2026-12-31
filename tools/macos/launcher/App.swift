// SPDX-License-Identifier: GPL-3.0-or-later
// AeroFrame's window. The settings model, the launch scripts and the setup steps under it come from WinMac (NOTICE).
import SwiftUI

@main
struct AeroFrameApp: App {
    @StateObject private var session = Session()
    var body: some Scene {
        Window(Brand.name, id: "main") {
            Launcher(s: session)
                .frame(minWidth: 940, minHeight: 660)
                .preferredColorScheme(.dark).tint(accent)
                .onReceive(NotificationCenter.default.publisher(for: NSApplication.willTerminateNotification)) { _ in session.cleanUp() }
        }
        .defaultSize(width: 1020, height: 760)
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentMinSize)
    }
}

enum Page: String, CaseIterable {
    case play = "Play", graphics = "Graphics", performance = "Performance", controls = "Controls"
    case logs = "Logs", support = "Support", about = "About"
    // Reached from the others.
    case setup = "Setup", advanced = "Advanced switches"

    static let sidebar: [Page] = [.play, .graphics, .performance, .controls, .logs, .support, .about]
    /// The sidebar's entry a page belongs to.
    var home: Page { self == .setup ? .support : self == .advanced ? .performance : self }
    var icon: String {
        switch self {
        case .play: "play.circle"
        case .graphics: "slider.horizontal.3"
        case .performance: "gauge.with.dots.needle.50percent"
        case .controls: "gamecontroller"
        case .logs: "doc.text"
        case .support: "heart"
        case .about: "info.circle"
        case .setup: "shippingbox"
        case .advanced: "terminal"
        }
    }
}

struct Launcher: View {
    @ObservedObject var s: Session
    @State private var page = Page.play
    @State private var warn = false
    @State private var reset = false
    @State private var search = ""
    @State private var copied = ""
    @State private var firstVisit = true
    @State private var links = Links.read(root)
    @AppStorage("shaderAdviceSeen") private var adviceSeen = false
    private let mac = MacInfo.current
    static let switches = Bundle.main.url(forResource: "switches", withExtension: "txt")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) }?
        .split(separator: "\n").map(String.init) ?? []

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().overlay(.white.opacity(0.04))
            HStack(spacing: 0) {
                sidebar
                Divider().overlay(.white.opacity(0.04))
                VStack(spacing: 0) {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 18) {
                            if page != .play { titleRow }
                            switch page {
                            case .play: play
                            case .graphics: graphics
                            case .performance: performance
                            case .controls:
                                Controls(settings: s.settings)
                                options(inputOptions.filter { opt in s.settings.active.contains { $0.id == opt.id } })
                            case .logs: LogsPage(s: s) { copy($0, "command") } 
                            case .support: support
                            case .about: about
                            case .setup: setup
                            case .advanced: advanced
                            }
                        }.frame(maxWidth: 860, alignment: .leading).frame(maxWidth: .infinity).padding(28)
                    }.id(page)
                    if page == .play { launchBar }
                }
            }
        }
        .background(ink).ignoresSafeArea()
        .onAppear {
            if firstVisit && s.needsSetup { page = .setup }
            firstVisit = false
        }
        .alert("Shader warm-up", isPresented: $warn) {
            Button("Cancel", role: .cancel) {}
            Button("Launch Game") { adviceSeen = true; s.start() }
        } message: { Text(shaderAdvice) }
        .alert(Brand.name, isPresented: Binding(get: { s.error != nil }, set: { if !$0 { s.error = nil } })) {
            Button("Open Logs") { page = .logs }
            Button("OK", role: .cancel) {}
        } message: { Text(s.error ?? "") }
        .alert("Reset all launch options?", isPresented: $reset) {
            Button("Cancel", role: .cancel) {}
            Button("Reset", role: .destructive) { s.settings = s.profile.reset(s.settings) }
        } message: { Text("Goes back to the Balanced profile and its defaults on the next start. Your game, saves and F10 choices stay as they are.") }
    }

    // MARK: Frame

    var header: some View {
        HStack(spacing: 12) {
            Mark(size: 30)
            Text(Brand.name).font(.system(size: 22, weight: .bold))
            Spacer()
            HStack(spacing: 6) {
                Circle().fill(s.running ? good : .white.opacity(0.25)).frame(width: 7, height: 7)
                Text(s.status).font(.callout).foregroundStyle(.secondary)
            }
            Pill(text: Brand.channel, colour: accent)
        }
        // Room for the window's three buttons.
        .padding(.leading, 88).padding(.trailing, 24).frame(height: 66)
    }

    var sidebar: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Page.sidebar, id: \.self) { item in
                let on = item == page.home
                Button { page = item } label: {
                    HStack(spacing: 11) {
                        Image(systemName: item.icon).font(.system(size: 15)).frame(width: 22)
                        Text(item.rawValue).lineLimit(1).fixedSize()
                        Spacer(minLength: 0)
                    }.fontWeight(on ? .semibold : .regular)
                        .padding(.horizontal, 13).frame(height: 40).contentShape(Rectangle())
                        .background(on ? picked : .clear, in: RoundedRectangle(cornerRadius: 10))
                }.buttonStyle(.plain).foregroundStyle(on ? accent : .white.opacity(0.74))
            }
            Spacer()
            if !links.donations.isEmpty {
                Button { page = .support } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "heart.fill").font(.system(size: 12))
                        Text("Support AeroFrame").font(.system(size: 12.5, weight: .semibold)).lineLimit(1).minimumScaleFactor(0.8)
                    }.foregroundStyle(ink).frame(maxWidth: .infinity).frame(height: 36)
                        .background(accent, in: RoundedRectangle(cornerRadius: 10)).contentShape(Rectangle())
                }.buttonStyle(.plain).padding(.bottom, 10)
            }
            Text(Brand.tagline).font(.caption).foregroundStyle(.secondary).padding(.horizontal, 13)
            Text(Brand.release).font(.caption2).foregroundStyle(.tertiary).padding(.horizontal, 13)
        }.padding(14).padding(.vertical, 6).frame(width: 194)
    }

    var titleRow: some View {
        HStack(alignment: .firstTextBaseline) {
            if page != page.home {
                Button { page = page.home } label: { Label(page.home.rawValue, systemImage: "chevron.left") }.buttonStyle(.plain).foregroundStyle(accent)
            }
            Text(page.rawValue).font(.system(size: 26, weight: .bold))
            Spacer()
            if [.graphics, .performance, .controls, .advanced].contains(page) {
                Button("Reset launch options") { reset = true }.buttonStyle(.plain).foregroundStyle(accent)
            }
        }
    }

    func heading(_ text: String) -> some View {
        Text(text).font(.system(size: 17, weight: .semibold)).padding(.top, 4)
    }
    func note(_ text: String) -> some View {
        Text(text).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
    }
    func openFile(_ name: String) { NSWorkspace.shared.open(root.appendingPathComponent(name)) }
    func copy(_ text: String, _ what: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        copied = what
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { if copied == what { copied = "" } }
    }

    // MARK: Play

    private var fit: MacInfo.Fit { mac.fit(airProfile: s.profile.mac != nil) }
    private var fitText: (String, Color, String) {
        switch fit {
        case .validated: ("Air profile selected", good, "The settings on this page were made and played on this kind of Mac.")
        case .near: ("Air profile · experimental here", caution, "The Air profile fits this chip and memory, but it was only played on a MacBook Air M5 with 8 GPU cores. Your results can differ.")
        case .untested: ("Experimental hardware", caution, "AeroFrame has not been played on this Mac. It starts with cautious settings: MetalFX or FSR 4 upscaling, no ray tracing and no frame generation.")
        case .small: ("Below 16 GB", caution, "The game’s memory does not fit well in less than 16 GB. Expect pauses and early exits.")
        }
    }

    var play: some View {
        Group {
            Panel {
                Text("YOUR MAC").font(.caption.weight(.semibold)).tracking(1.4).foregroundStyle(accent)
                HStack(alignment: .center) {
                    VStack(alignment: .leading, spacing: 5) {
                        Text(mac.title).font(.system(size: 24, weight: .bold))
                        Text(mac.detail).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Pill(text: fitText.0, colour: fitText.1)
                }
                if fit != .validated { note(fitText.2) }
            }
            heading("Game profile")
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: 3), spacing: 12) { ForEach(GameProfile.allCases, id: \.self, content: card) }
            if s.profile.mac != nil {
                note(s.settings.look.evidence)
            } else {
                note("On this Mac the profiles set the resolution and upscaling only: " + (s.settings.look == .performance ? "1280 × 720." : s.settings.look == .fidelity ? "1920 × 1080 at the game’s own render size." : "1920 × 1080 from a smaller render size.") + " None has been played on it.")
            }
            Panel {
                ForEach(Array(s.settings.summary.enumerated()), id: \.offset) { i, row in
                    if i > 0 { Divider().overlay(.white.opacity(0.03)) }
                    HStack {
                        Text(row.0).foregroundStyle(.secondary)
                        Spacer()
                        Text(row.1).fontWeight(.medium)
                    }
                }
            }
            if !s.settings.changedPicture.isEmpty {
                HStack {
                    note("You changed \(s.settings.changedPicture.count) of the profile’s picture or memory options.")
                    Button("Use the profile as it is") { for key in s.settings.changedPicture { s.settings.values[key] = nil } }.buttonStyle(.plain).foregroundStyle(accent)
                }
            }
            note("AeroFrame adds no limit to native FPS. Generated pictures raise displayed FPS only. In the game, F10 (or fn + F10) opens the settings menu.")
        }
    }

    func card(_ look: GameProfile) -> some View {
        let on = s.settings.look == look
        return Button { s.settings.look = look } label: {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Image(systemName: look.icon).font(.system(size: 17)).foregroundStyle(on ? accent : .secondary)
                    Spacer()
                    if !(look.tested && s.profile.mac != nil) { Text("Experimental").font(.caption2.weight(.semibold)).foregroundStyle(caution) }
                }.frame(height: 22)
                Text(look.title).font(.system(size: 16, weight: .semibold)).lineLimit(1).minimumScaleFactor(0.8)
                Text(look.tag).font(.callout).foregroundStyle(on ? accent : .secondary).lineLimit(1).minimumScaleFactor(0.8)
            }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
                .background(on ? picked : slate, in: RoundedRectangle(cornerRadius: 12))
                .overlay(RoundedRectangle(cornerRadius: 12).stroke(on ? accent.opacity(0.75) : .white.opacity(0.06), lineWidth: on ? 1.5 : 1))
                .contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : []).disabled(s.running)
    }

    var launchBar: some View {
        VStack(spacing: 0) {
            Divider().overlay(.white.opacity(0.04))
            HStack(spacing: 16) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(s.settings.exe.isEmpty ? "No game chosen" : URL(fileURLWithPath: s.settings.exe).deletingPathExtension().lastPathComponent)
                        .fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
                    Button(s.settings.exe.isEmpty ? "Choose your own copy’s .exe" : "Change game") { s.choose("exe") }
                        .buttonStyle(.plain).font(.callout).foregroundStyle(accent).disabled(s.running)
                }
                Spacer()
                Button {
                    if s.running { page = .logs }
                    else if s.needsSetup { page = .setup }
                    else if s.settings.exe.isEmpty { s.choose("exe") }
                    else if let issue = s.settings.problem(root: root) { s.error = issue }
                    else if adviceSeen { s.start() }
                    else { warn = true }
                } label: {
                    Label(s.running ? (s.settingUp ? "View Setup" : "Game Running") : s.needsSetup ? "Set Up AeroFrame" : s.settings.exe.isEmpty ? "Choose Game" : "Launch Game",
                          systemImage: s.running ? "waveform" : s.needsSetup ? "shippingbox.fill" : s.settings.exe.isEmpty ? "folder.fill" : "play.fill")
                }.buttonStyle(Primary()).keyboardShortcut(.defaultAction)
            }.padding(.horizontal, 28).padding(.vertical, 14).background(slate.opacity(0.7))
        }
    }

    // MARK: Graphics and performance

    var graphics: some View {
        Group {
            heading("Picture")
            options([quick[1]] + display.filter { !["WINMAC_PREWARM", "WINMAC_METAL_FPS_OVERLAY", "WINMAC_METAL_HUD_SCALE", "WINMAC_SETTINGS_MENU"].contains($0.id) })
            heading("Lighting")
            options([quick[2]])
            switch s.settings.values["RAYS"] {
            case "compute": options(compute)
            case "1":
                if s.settings.ignoredOverrides.contains(where: { s.settings.extra[$0] != nil }) {
                    note("Hardware rays ignores conflicting Advanced switches for tracing and replacement shaders.")
                }
            case "hybrid": options(hybrid)
            default: EmptyView()
            }
            note("Ray tracing is experimental on 16 GB Macs: it is not part of any AeroFrame profile.")
            heading("Screen effects")
            options(screenEffects)
            note("A change takes effect on the next start, which translates those few shaders again.")
            heading("World")
            options(world)
            if s.profile.mac != nil {
                note("The Air profile runs at half the game’s crowds and traffic and 70 % of its draw distance, which is what a MacBook Air M5 keeps up with. Raise them here if you prefer a fuller city over frame rate.")
            }
        }
    }

    var performance: some View {
        Group {
            Panel {
                Text("Three numbers, three meanings").font(.headline)
                fps("Native FPS", "Frames the game renders. They decide how it responds, and AeroFrame adds no limit to them.")
                fps("Generated FPS", "Pictures made between native frames by AMD Redstone or MetalFX. They smooth motion and do not make input faster.")
                fps("Displayed FPS", "Native and generated together, up to your screen’s refresh rate.")
            }
            heading("On-screen information")
            options(display.filter { ["WINMAC_METAL_FPS_OVERLAY", "WINMAC_METAL_HUD_SCALE", "WINMAC_SETTINGS_MENU"].contains($0.id) })
            heading("Shaders")
            options(display.filter { $0.id == "WINMAC_PREWARM" })
            HStack(spacing: 10) {
                Button("Prepare all pipelines") { s.start(prewarmMode: "pipelines"); if s.running { page = .logs } }
                Button("Prepare recent pipelines") { s.start(prepareRecent: true); if s.running { page = .logs } }
            }.disabled(s.running || s.needsSetup || s.settings.exe.isEmpty)
            note("Prepares Metal pipelines ahead of play, all of them or those of earlier sessions. It starts the game’s tools, not your saved game.")
            heading("Memory and runtime")
            options(memoryOptions + [quick[0]])
            Button { page = .advanced } label: { Label("Advanced switches", systemImage: "terminal") }.buttonStyle(.plain).foregroundStyle(accent)
        }
    }

    func fps(_ name: String, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 14) {
            Text(name).fontWeight(.medium).foregroundStyle(accent).frame(width: 112, alignment: .leading)
            note(text)
        }
    }

    func options(_ list: [Option]) -> some View {
        let active = Set(s.settings.active.map(\.id))
        return Panel {
            ForEach(list) { opt in
                if opt.id != list.first?.id { Divider().overlay(.white.opacity(0.03)) }
                HStack {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(opt.name).fontWeight(.medium)
                        let hint = opt.id == "RAYS" ? s.settings.lightingHint
                            : opt.id == upscaler.id ? s.settings.upscalerHint(fsrInstalled: s.fsrInstalled)
                            : opt.id == displayFrameGeneration.id ? s.settings.frameGenerationHint(redstoneInstalled: Settings.redstoneInstalled())
                            : opt.id == wineRuntime.id ? s.settings.runtimeHint(arm64Installed: s.arm64Installed, crossArch: s.arm64CrossArch)
                            : opt.hint
                        if !hint.isEmpty { note(hint) }
                    }
                    Spacer(minLength: 20)
                    Picker(opt.name, selection: Binding<String?>(
                        get: { s.settings.values[opt.id] }, set: { selection in
                            s.settings.values[opt.id] = selection
                            if let size = s.settings.values["WINMAC_OUTPUT"], !s.settings.supportsOutput(size) {
                                s.settings.values["WINMAC_OUTPUT"] = nil
                            }
                        }
                    )) {
                        let fsr = opt.id != upscaler.id || s.fsrInstalled
                        let grid = opt.id != upscaler.id || s.fsrReducedGrid
                        Text(opt.id == "WINMAC_PROMPTS" ? s.settings.padDefault(opt) : s.settings.defaultLabel(opt)).tag(nil as String?)
                        ForEach(opt.id == upscaler.id ? s.settings.upscalerChoices : opt.choices, id: \.0) { value, label in
                            let itemLabel = opt.id == wineRuntime.id
                                ? s.settings.runtimeLabel(value, label, arm64Installed: s.arm64Installed, crossArch: s.arm64CrossArch)
                                : opt.id == displayFrameGeneration.id
                                ? s.settings.frameGenerationLabel(value, label, redstoneInstalled: Settings.redstoneInstalled())
                                : opt.id == "WINMAC_REDSTONE_NEURAL" && value == "1" && !s.neuralReady ? "On (not prepared)"
                                : s.settings.upscalerLabel(value, label, fsrInstalled: fsr, reducedGrid: grid)
                            let runtimeDisabled = opt.id == wineRuntime.id && (
                                (value == "arm64-crossarch" && (!s.arm64Installed || !s.arm64CrossArch))
                                || (value == "arm64-fex" && !s.arm64Installed))
                            Text(itemLabel).tag(Optional(value))
                                .disabled((opt.id == "WINMAC_OUTPUT" && !s.settings.supportsOutput(value))
                                          || (!fsr && value.hasPrefix("fsr4-"))
                                          || (!grid && Settings.needsReducedGrid(value))
                                          || (value == "redstone" && (!Settings.redstoneInstalled() || !s.settings.redstoneFits))
                                          || (opt.id == "WINMAC_REDSTONE_NEURAL" && value == "1" && !s.neuralReady)
                                          || runtimeDisabled)
                        }
                    }.labelsHidden().fixedSize().frame(width: 230, alignment: .trailing).disabled(!active.contains(opt.id))
                }.help(opt.id)
                if opt.id == "WINMAC_KEYMAP" {
                    Divider()
                    DualSenseControls(settings: $s.settings, seed: s.profile.seed)
                }
            }
        }
    }

    // MARK: Setup

    func path(_ label: String, _ value: String, _ kind: String) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 4) {
                Text(label).fontWeight(.medium)
                Text(value.isEmpty ? "None selected" : value).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(value)
            }
            Spacer()
            if kind == "toml" && !value.isEmpty { Button("Clear") { s.settings.profile = "" } }
            Button("Choose…") { s.choose(kind) }
        }
    }

    var setup: some View {
        Group {
            SetupGuide(s: s, links: links) { page = .logs }
            heading("Game files")
            Panel {
                path("Game executable", s.settings.exe, "exe")
                path("Game folder", s.settings.folder, "folder")
                path("Optional title profile", s.settings.profile, "toml")
                note("AeroFrame comes without any game. Choosing an executable sets the game folder to its parent; for a nested executable, choose the game’s root folder separately.")
            }
            heading("Saves")
            Panel {
                HStack {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Saves folder").fontWeight(.medium)
                        Text(s.savesFolder.path).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle).help(s.savesFolder.path)
                    }
                    Spacer()
                    Button("Show in Finder") {
                        try? fm.createDirectory(at: s.savesFolder, withIntermediateDirectories: true)
                        NSWorkspace.shared.open(s.savesFolder)
                    }
                    if !s.savesDefault { Button("Use default") { s.resetSavesFolder() }.disabled(s.running) }
                    Button("Change…") { s.chooseSavesFolder() }.disabled(s.running)
                }
                note(s.savesShared
                     ? "Saves, in-game settings and controls, shared by Rosetta 2 and Native ARM64 Wine, and with WinMac if you used it before. Changing the folder copies everything into the new one and leaves the old one as it is; when two copies differ, the newest saves are used and the other copy goes to Backups in the folder."
                     : "WINMAC_DATA_DIR, WINMAC_SAVES_FOLDER=0 or data_dir in winmac.toml keeps saves elsewhere, so this folder is not used.")
            }
        }
    }

    var advanced: some View {
        let managed = PadOptions.keys.union(allOptions.map(\.id) + ["WINMAC_GAME_DIR", "WINMAC_TITLE_PROFILE", "WINMAC_GPU", "WINMAC_GAME_EXE"])
        let known = Set(Self.switches).union(s.settings.extra.keys).subtracting(managed)
        let filtered = known.filter { search.isEmpty || $0.localizedCaseInsensitiveContains(search) }.sorted()
        let custom = search.uppercased()
        return Group {
            note("The engine’s own switches, with the names they have in its scripts and guides. A switch turned on here is sent as you write it, an empty value too.")
            HStack {
                TextField("Search switches", text: $search).textFieldStyle(.roundedBorder)
                Button("Tuning guide") { openFile("docs/tuning.md") }
            }
            if filtered.isEmpty {
                if Settings.validCustomKey(custom) && !managed.contains(custom) {
                    Button("Add " + custom) { s.settings.extra[custom] = "" }
                } else {
                    note("No extra switches found. Use the regular pages for built-in options, or type a full WINMAC_ name to add a switch.")
                }
            }
            if s.settings.hardwareRays { Text("Hardware rays controls the replacement pack and tracing settings. Conflicting switches are dimmed.").foregroundStyle(accent) }
            LazyVStack(spacing: 12) {
                ForEach(filtered, id: \.self) { key in
                    HStack {
                        Toggle(key, isOn: Binding(get: { s.settings.extra[key] != nil }, set: { s.settings.extra[key] = $0 ? "" : nil }))
                            .font(.system(.callout, design: .monospaced))
                        Spacer()
                        TextField("Value", text: Binding(get: { s.settings.extra[key] ?? "" }, set: { s.settings.extra[key] = $0 }))
                            .textFieldStyle(.roundedBorder).frame(width: 155).disabled(s.settings.extra[key] == nil)
                    }.disabled(s.settings.ignoredOverrides.contains(key))
                }
            }
        }
    }

    // MARK: Support and About

    func link(_ title: String, _ icon: String, _ text: String, _ url: URL) -> some View {
        HStack(spacing: 14) {
            Image(systemName: icon).font(.system(size: 17)).foregroundStyle(accent).frame(width: 26)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).fontWeight(.medium)
                note(text)
            }
            Spacer()
            Link("Open ↗", destination: url).foregroundStyle(accent)
        }
    }

    var support: some View {
        Group {
            Panel {
                HStack(alignment: .top, spacing: 16) {
                    Image(systemName: "heart.fill").font(.system(size: 24)).foregroundStyle(accent)
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Support AeroFrame").font(.system(size: 18, weight: .semibold))
                        note("AeroFrame is free. If you enjoy the project, consider supporting its continued development.")
                        HStack(spacing: 12) {
                            ForEach(links.donations, id: \.url) { item in
                                Link(destination: item.url) { HStack(spacing: 9) { PlatformIcon(url: item.url); Text(item.name) } }
                                    .buttonStyle(Primary()).help("Opens \(item.url.absoluteString) in your browser")
                            }
                        }.padding(.top, 4)
                        Text("Donations are optional, unlock nothing, and go to AeroFrame’s maintainer, not to the authors of the projects it is built on.")
                            .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            if let github = links.githubURL, let issues = links.issuesURL, let releases = links.releasesURL {
                heading("Community")
                Panel {
                    link("GitHub", "chevron.left.forwardslash.chevron.right", "Source code, releases and the changelog.", github)
                    Divider().overlay(.white.opacity(0.03))
                    link("Issues and feedback", "bubble.left.and.bubble.right", "Report a problem, ask, or share an idea or your results on GitHub Issues. Attach a clean log or a benchmark from the Logs page, never game files or saves.", issues)
                    Divider().overlay(.white.opacity(0.03))
                    link("New versions", "arrow.down.circle", "AeroFrame never looks for updates by itself. You have \(Brand.release).", releases)
                }
            }
            heading("Setup and help")
            Panel {
                HStack {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Setup").fontWeight(.medium)
                        note("Components, FSR 4 Lite, AMD Redstone, your game files and the saves folder.")
                    }
                    Spacer()
                    if s.needsSetup { Pill(text: "Needed", colour: caution) }
                    Button("Open Setup") { page = .setup }
                }
                Divider().overlay(.white.opacity(0.03))
                HStack {
                    Button("Installation") { openFile("START HERE.txt") }
                    Button("Troubleshooting") { openFile("docs/TROUBLESHOOTING.md") }
                    Button("Known limitations") { openFile("docs/KNOWN-LIMITATIONS.md") }
                    Button("Changelog") { openFile("CHANGELOG.md") }
                }
            }
            heading("First start")
            Panel { Text(shaderAdvice).lineSpacing(3).fixedSize(horizontal: false, vertical: true) }
        }
    }

    var about: some View {
        Group {
            VStack(spacing: 18) {
                HStack(spacing: 22) {
                    Mark(size: 84)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(Brand.name.uppercased()).font(.system(size: 34, weight: .bold)).tracking(1)
                        Text(Brand.tagline).font(.title3).foregroundStyle(.secondary)
                    }
                }
                Divider().overlay(.white.opacity(0.05)).frame(width: 300)
                Text(Brand.second).foregroundStyle(.secondary)
                Text("\(Brand.release) · engine \(Brand.engine)").font(.callout).foregroundStyle(.tertiary).textSelection(.enabled)
            }.frame(maxWidth: .infinity).padding(.vertical, 30)
                .background(slate, in: RoundedRectangle(cornerRadius: 14))
            heading("What it is built on")
            Panel {
                note("AeroFrame is a modified version of WinMac, changed from December 2026 on, and holds parts of other free projects. It is independent: none of their authors made, reviewed or endorse this version.")
                credit("Contains code from WinMac by sahib453 and the WinMac contributors", "https://github.com/sahib453/WinMac")
                credit("Contains parts of HybridMac by bobaknabe", "https://github.com/TheHandsomeShr3k/HybridMac")
                credit("Contains parts of Silica by Silica01", "https://github.com/Silica01/Silica")
                note("The full list, with what comes from where and what was changed, is in the notices.")
                HStack {
                    Button("Notices and credits") { openFile("NOTICE") }
                    Button("Licence (GPL 3)") { openFile("LICENSE") }
                    Button("Third-party licences") { openFile("docs/THIRD-PARTY.md") }
                    Button("Source code") { NSWorkspace.shared.open(root) }
                }
            }
            Panel {
                note("Copyright © 2026 AeroFrame contributors, and the authors named in the notices. Free software under the GNU General Public License, version 3 or later: you may use, study, share and change it under those terms. It comes WITHOUT ANY WARRANTY, to the extent permitted by law.")
                note("AeroFrame contains no game, game files or console software, and needs your own lawful copy. It is not affiliated with or endorsed by any game developer or publisher, Apple, AMD, Microsoft or CodeWeavers. Apple, MacBook Air, Metal and Rosetta are trademarks of Apple Inc.; AMD and FidelityFX are trademarks of Advanced Micro Devices, Inc. All other trademarks belong to their owners.")
            }
        }
    }

    func credit(_ text: String, _ address: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(text).fontWeight(.medium)
            Link(address, destination: URL(string: address)!).font(.callout).foregroundStyle(accent)
        }
    }
}
