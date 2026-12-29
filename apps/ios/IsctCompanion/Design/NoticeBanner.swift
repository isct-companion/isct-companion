import IsctCore
import SwiftUI

struct NoticeBanner<Content: View>: View {
    /// The tint behind the content.
    let background: Color
    @ViewBuilder let content: () -> Content

    init(background: Color, @ViewBuilder content: @escaping () -> Content) {
        self.background = background
        self.content = content
    }

    init(important: Bool, @ViewBuilder content: @escaping () -> Content) {
        self.init(background: important ? Theme.dangerSoft : Theme.surface, content: content)
    }

    var body: some View {
        content()
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(Theme.space7)
            .background(background, in: RoundedRectangle(cornerRadius: Theme.radiusSurface, style: .continuous))
    }
}

struct ProblemBanner: View {
    let text: String
    var dismiss: (() -> Void)? = nil
    var retry: (() -> Void)? = nil

    var body: some View {
        NoticeBanner(important: true) {
            HStack(alignment: .firstTextBaseline, spacing: Theme.space5) {
                Image(systemName: "exclamationmark.circle.fill").foregroundStyle(Theme.danger)
                Text(text).foregroundStyle(Theme.ink)
                Spacer()
                if let retry { Button(t("common.retry"), action: retry).fontWeight(.semibold) }
                if let dismiss {
                    Button(action: dismiss) { Image(systemName: "xmark") }
                        .accessibilityLabel(t("common.close"))
                }
            }
            .font(.subheadline)
            .tint(Theme.accent)
        }
    }
}

extension View {
    /// A page's failure over its content, until another attempt or dismissal.
    func pageProblem(_ problem: String?, dismiss: @escaping () -> Void) -> some View {
        safeAreaInset(edge: .top, spacing: 0) {
            if let problem {
                ProblemBanner(text: problem, dismiss: dismiss)
                    .padding(.horizontal, Theme.gutter)
            }
        }
    }
}

struct AnnouncementBanners: View {
    @Environment(AppModel.self) private var model
    let items: [AnnouncementView]

    var body: some View {
        if let first = items.first {
            banner(first)
            if items.count > 1 {
                DisclosureGroup(t("announcements.more", ["count": String(items.count - 1)])) {
                    ForEach(Array(items.dropFirst()), id: \.id) { banner($0) }
                }
            }
        }
    }

    /// One alert: the severity's tint and icon leading, the bold title with
    /// the body below, the link, and the close button at the far right when
    /// Core says it may be closed.
    private func banner(_ item: AnnouncementView) -> some View {
        let (tint, soft, icon): (Color, Color, String) = switch item.severity {
        case .info: (Theme.accent, Theme.accentSoft, "info.circle.fill")
        case .warning: (Theme.warn, Theme.warnSoft, "exclamationmark.triangle.fill")
        case .critical: (Theme.danger, Theme.dangerSoft, "exclamationmark.octagon.fill")
        }
        return NoticeBanner(background: soft) {
            HStack(alignment: .firstTextBaseline, spacing: Theme.space5) {
                Image(systemName: icon).foregroundStyle(tint).accessibilityHidden(true)
                VStack(alignment: .leading, spacing: Theme.space2) {
                    Text(item.title).font(.headline)
                    Text(item.body).font(.subheadline)
                    if let link = item.action, let url = URL(string: link.url) {
                        Link(link.label, destination: url).font(.subheadline.weight(.semibold))
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if item.closable {
                    Button {
                        Task { await model.dismissAnnouncement(item.id) }
                    } label: {
                        Image(systemName: "xmark").foregroundStyle(Theme.muted)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(t("common.close"))
                }
            }
            .foregroundStyle(Theme.ink)
        }
    }
}
