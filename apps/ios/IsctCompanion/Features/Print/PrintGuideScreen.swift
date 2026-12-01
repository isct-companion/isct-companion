import SwiftUI
import UniformTypeIdentifiers

/// What the campus printer takes and the two ways in, opened from 今日's
/// print button, as on Android: share a file to "Print via campus printer"
/// from another app, or pick one here and go straight to the print screen.
/// The picker offers only what the print screen prints, PDFs and pictures.
struct PrintGuideRoute: Hashable {}

struct PrintGuideScreen: View {
    @Environment(\.openCampusPrint) private var openCampusPrint
    @State private var picking = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.space4) {
                Text(t("campusPrint.guide.intro"))
                    .font(.subheadline)
                    .foregroundStyle(Theme.muted)
                way(systemImage: "square.and.arrow.up", title: t("campusPrint.guide.shareTitle")) {
                    Text(t("campusPrint.guide.shareIos"))
                }
                way(systemImage: "folder", title: t("campusPrint.guide.pickTitle")) {
                    Text(t("campusPrint.guide.pickBody"))
                    Button { picking = true } label: {
                        Label(t("campusPrint.guide.pickButton"), systemImage: "folder")
                            .font(.headline)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, Theme.space3)
                    }
                    .buttonStyle(.borderedProminent)
                    .padding(.top, Theme.space2)
                }
                Label {
                    Text(t("campusPrint.guide.formats"))
                } icon: {
                    Image(systemName: "info.circle.fill").foregroundStyle(Theme.warn)
                }
                .font(.subheadline)
                .padding(Theme.space8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.warnSoft, in: RoundedRectangle(cornerRadius: Theme.radiusSurface, style: .continuous))
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.bottom, Theme.space10)
        }
        .background(Theme.bg)
        .navigationTitle(t("campusPrint.guide.title"))
        .navigationBarTitleDisplayMode(.inline)
        .fileImporter(isPresented: $picking, allowedContentTypes: [.pdf, .image]) { result in
            guard case let .success(url) = result else { return }
            openCampusPrint(CampusPrintRequest(url: url, name: url.lastPathComponent, scoped: true))
        }
    }

    private func way(systemImage: String, title: String, @ViewBuilder content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: Theme.space5) {
            HStack(spacing: Theme.space6) {
                Image(systemName: systemImage)
                    .font(.title3)
                    .foregroundStyle(Theme.accent)
                    .frame(width: 40, height: 40)
                    .background(Theme.accentSoft, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                Text(title).font(.headline).foregroundStyle(Theme.ink)
            }
            content()
                .foregroundStyle(Theme.ink)
        }
        .padding(Theme.space8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusSurface, style: .continuous))
    }
}
