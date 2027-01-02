import ImageIO
import IsctWidgets
import SwiftUI

/// A picture in LMS text, loaded by Core like any course file and within its
/// automatic download limit. It is as wide as the text has room for, never
/// enlarged, and opens what the teacher linked it to, else itself. One that
/// cannot be loaded is a file row in its place, until the LMS account signs
/// in again.
struct LMSPicture: View {
    /// Core's `LmsBlock.picture`.
    struct Source {
        let source: String
        let opens: String
        let name: String
        let width: CGFloat?
        let height: CGFloat?
    }

    let picture: Source
    let courseId: String
    @Environment(AppModel.self) private var model
    @State private var image: CGImage?
    @State private var lost = false

    private var signedIn: Bool { model.profileSession(.science)?.state == .normal }

    var body: some View {
        Group {
            if lost {
                MaterialButton(title: picture.name, kind: .file, source: picture.opens, courseId: courseId)
            } else {
                MaterialOpener(title: picture.name, source: picture.opens, courseId: courseId) { _ in shown }
                    .accessibilityLabel(picture.name)
            }
        }
        .task(id: signedIn) {
            guard image == nil, signedIn || !lost else { return }
            lost = false
            let loaded = await load()
            guard !Task.isCancelled else { return }
            image = loaded
            lost = loaded == nil
        }
    }

    @ViewBuilder private var shown: some View {
        if let image {
            let natural = CGFloat(image.width)
            Image(decorative: image, scale: 1)
                .resizable()
                .scaledToFit()
                .background(IsctTokens.colorPaper)
                .clipShape(RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous))
                .frame(maxWidth: min(picture.width ?? natural, natural))
        } else if let width = picture.width, let height = picture.height {
            place.aspectRatio(width / height, contentMode: .fit).frame(maxWidth: width)
        } else {
            place.frame(maxWidth: .infinity).frame(height: 100)
        }
    }

    /// Where the picture will be: as tall as its size says, or a few lines.
    private var place: some View {
        RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous).fill(Theme.surface2)
    }

    private func load() async -> CGImage? {
        // One that cannot be had now leaves its place to the file itself,
        // which says why.
        guard case let .ready(file, _)? = try? await model.loadPicture(courseId: courseId, source: picture.source) else { return nil }
        let url = URL(fileURLWithPath: file.path)
        // Wider than the widest text on an iPad, in its pixels.
        return await Task.detached { CGImage.reading(url, longestSide: 2400) }.value
    }
}

extension CGImage {
    /// The picture in a file, upright and no larger than `longestSide` pixels.
    nonisolated static func reading(_ url: URL, longestSide: Int) -> CGImage? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: longestSide,
        ]
        return CGImageSourceCreateWithURL(url as CFURL, nil)
            .flatMap { CGImageSourceCreateThumbnailAtIndex($0, 0, options as CFDictionary) }
    }
}
