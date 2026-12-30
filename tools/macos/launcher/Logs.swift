// SPDX-License-Identifier: GPL-3.0-or-later
// The Logs page: the running session, its figures, and what can be shared of them.
import SwiftUI

struct LogsPage: View {
    @ObservedObject var s: Session
    var copy: (String) -> Void
    @State private var benchmark: Benchmark?
    @State private var working = false
    @State private var said = ""

    var body: some View {
        Group {
            Panel {
                HStack {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Benchmark").font(.system(size: 17, weight: .semibold))
                        Text(benchmark == nil ? "Reads your last session’s log: play first, then export." : "Only these figures and named settings go into the file.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if working { ProgressView().controlSize(.small) }
                    // Two clicks: make it, save it.
                    if let benchmark {
                        Button("Copy") { copy(benchmark.text); said = "Copied." }
                        Button("Save to Downloads") { save { try benchmark.save(in: $0) } }.buttonStyle(.borderedProminent)
                    } else {
                        Button("Export benchmark") { measure() }.buttonStyle(.borderedProminent).disabled(working || s.lastGameLog == nil)
                    }
                }
                if let b = benchmark {
                    HStack(spacing: 12) {
                        tile("Native FPS", b.nativeFPS, "rendered by the game", accent)
                        tile("Generated FPS", b.generatedFPS, b.generator == "Off" ? "frame generation off" : "made by " + b.generator, .secondary)
                        tile("Displayed FPS", b.displayedFPS, "on the screen", .white)
                    }
                    Text(String(format: "%.0f minutes · native median %.1f · slowest tenth under %.1f · GPU %.1f ms a frame · %d pauses over 100 ms",
                                b.minutes, b.nativeMedian, b.nativeLow, b.gpuMs, b.longFrames))
                        .font(.callout).foregroundStyle(.secondary)
                }
                if !said.isEmpty { Text(said).font(.callout).foregroundStyle(good).textSelection(.enabled) }
            }
            Panel {
                HStack {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Shareable log").fontWeight(.semibold)
                        Text("The start and end of the last log, with names, paths, e-mail and network addresses, serial numbers and keys taken out. Saved in Downloads, never sent. Read it before you post it.")
                            .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 20)
                    Button("Save clean log") { share() }.disabled(working || s.lastLog == nil)
                }
                Divider().overlay(.white.opacity(0.03))
                Toggle("Keep each session’s log (about 20 MB an hour, in bench-logs)", isOn: $s.settings.keepLog).toggleStyle(.switch)
                HStack {
                    Button("Open logs folder") {
                        try? fm.createDirectory(at: logs, withIntermediateDirectories: true)
                        NSWorkspace.shared.open(logs)
                    }
                    if !s.profile.external && !s.settings.exe.isEmpty { Button("Copy launch command") { copy(s.settings.command); said = "Copied. Run it from the AeroFrame folder." } }
                }
            }
            Panel {
                HStack {
                    Text(s.settingUp ? "Setup" : "Session").fontWeight(.semibold)
                    Text(s.status).foregroundStyle(.secondary)
                    Spacer()
                    if let log = s.log { Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([log]) } }
                }
                Text(s.settingUp ? "Keep AeroFrame open during setup." : "Quit from the game’s menu or close its window.").font(.callout).foregroundStyle(.secondary)
                Text(s.output.isEmpty ? "No output yet." : String(s.output.suffix(2400)))
                    .font(.system(.caption, design: .monospaced)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
        }.onAppear { s.refresh() }
    }

    func tile(_ name: String, _ value: Double, _ text: String, _ colour: Color) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(name).font(.callout).foregroundStyle(.secondary)
            Text(String(format: "%.1f", value)).font(.system(size: 26, weight: .bold)).monospacedDigit().foregroundStyle(colour)
            Text(text).font(.caption).foregroundStyle(.tertiary).lineLimit(1)
        }.padding(14).frame(maxWidth: .infinity, alignment: .leading).background(ink.opacity(0.7), in: RoundedRectangle(cornerRadius: 10))
    }

    private func measure() {
        guard let file = s.lastGameLog else { return }
        working = true
        said = ""
        Task {
            let found = await Task.detached { (try? Data(contentsOf: file, options: .mappedIfSafe)).flatMap { Benchmark(log: $0) } }.value
            working = false
            benchmark = found
            if found == nil { s.error = "That log has no frame figures yet. Play for a few minutes with the native Metal backend, then try again." }
        }
    }

    private func share() {
        guard let file = s.lastLog else { return }
        let redactor = Redactor(game: s.settings.exe, folder: s.settings.folder)
        working = true
        Task {
            let text = await Task.detached { (try? Data(contentsOf: file, options: .mappedIfSafe)).map { redactor.clean(log: $0) } }.value
            working = false
            guard let text else { s.error = "The log could not be read."; return }
            save { folder in
                let format = DateFormatter()
                format.locale = Locale(identifier: "en_US_POSIX")
                format.dateFormat = "yyyyMMdd-HHmmss"
                let place = folder.appendingPathComponent("AeroFrame-log-\(format.string(from: Date())).txt")
                try Data(text.utf8).write(to: place, options: .withoutOverwriting)
                return place
            }
        }
    }

    private func save(_ write: (URL) throws -> URL) {
        do {
            let folder = try fm.url(for: .downloadsDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            let file = try write(folder)
            said = "Saved as \(file.lastPathComponent) in Downloads."
            NSWorkspace.shared.activateFileViewerSelecting([file])
        } catch { s.error = error.localizedDescription }
    }
}
