// SPDX-License-Identifier: GPL-3.0-or-later
// Where the project's links go: aeroframe-links.json beside the app. A link left empty is shown as not set, never guessed.
import Foundation

struct Links: Decodable {
    struct Donation: Decodable {
        var name = ""
        var url = ""
    }
    var github: String?
    var issues: String?
    var releases: String?
    var discord: String?
    var donate: [Donation]?

    static let file = "aeroframe-links.json"

    /// Web addresses only, and only over HTTPS.
    static func web(_ text: String?) -> URL? {
        guard let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), let url = URL(string: text),
              url.scheme == "https", let host = url.host(), host.contains(".") else { return nil }
        return url
    }

    var githubURL: URL? { Self.web(github) }
    var issuesURL: URL? { Self.web(issues) ?? githubURL?.appendingPathComponent("issues") }
    var releasesURL: URL? { Self.web(releases) ?? githubURL?.appendingPathComponent("releases") }
    var discordURL: URL? { Self.web(discord) }
    var donations: [(name: String, url: URL)] {
        (donate ?? []).compactMap { item in Self.web(item.url).map { (item.name.isEmpty ? "Donate" : item.name, $0) } }
    }

    static func read(_ root: URL) -> Links {
        (try? JSONDecoder().decode(Links.self, from: Data(contentsOf: root.appendingPathComponent(file)))) ?? Links()
    }
}
