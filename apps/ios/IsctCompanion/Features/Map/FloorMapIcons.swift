import IsctCore
import SwiftUI
import UIKit

/// Screen-sized wayfinding badges shared by MapKit annotations and raised floor plates.
final class FloorMapIcons {
    private var images: [String: UIImage] = [:]
    private var imageTraits: UITraitCollection?

    private func cached(_ key: String, traits: UITraitCollection, draw: () -> UIImage) -> UIImage {
        if imageTraits != traits {
            images.removeAll()
            imageTraits = traits
        }
        if let image = images[key] { return image }
        let image = draw()
        images[key] = image
        return image
    }

    private static let side: CGFloat = 28

    func amenity(_ key: String, tone: CampusMapAmenityTone, traits: UITraitCollection) -> UIImage {
        let fill: UIColor = switch tone {
        case .aed: .systemRed
        case .restroom: .systemBlue
        case .stay: .systemGreen
        case .passage: .systemGray
        }
        let size: CGFloat = tone == .passage ? 24 : Self.side
        return cached(key, traits: traits) {
            Self.image(key, size: size, radius: size * 0.26, tint: .white, fill: fill,
                       rim: UIColor(Theme.surface), width: 1.5, traits: traits)
        }
    }

    func entrance(selected: Bool, traits: UITraitCollection) -> UIImage {
        cached(selected ? "entrance-selected" : "entrance", traits: traits) {
            Self.image("entrance", size: Self.side, radius: Self.side / 2,
                       tint: UIColor(selected ? Theme.accentInk : Theme.accent),
                       fill: UIColor(selected ? Theme.accent : Theme.surface),
                       rim: UIColor(Theme.line), width: 1, traits: traits)
        }
    }

    private static func image(_ key: String, size: CGFloat, radius: CGFloat, tint: UIColor, fill: UIColor,
                              rim: UIColor, width: CGFloat, traits: UITraitCollection) -> UIImage {
        let format = UIGraphicsImageRendererFormat(for: traits)
        let bounds = CGRect(x: 0, y: 0, width: size, height: size)
        return UIGraphicsImageRenderer(bounds: bounds, format: format).image { _ in
            fill.resolvedColor(with: traits).setFill()
            UIBezierPath(roundedRect: bounds, cornerRadius: radius).fill()
            let edge = UIBezierPath(roundedRect: bounds.insetBy(dx: width / 2, dy: width / 2),
                                    cornerRadius: radius - width / 2)
            rim.resolvedColor(with: traits).setStroke()
            edge.lineWidth = width
            edge.stroke()
            let icon = UIImage(named: "CampusMap/\(key)", in: nil, compatibleWith: traits)?
                .withTintColor(tint.resolvedColor(with: traits), renderingMode: .alwaysOriginal)
            icon?.draw(in: bounds.insetBy(dx: size * 0.18, dy: size * 0.18))
        }
    }
}
