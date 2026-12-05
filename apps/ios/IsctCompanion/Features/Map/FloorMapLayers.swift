import IsctCore
import MapKit
import SwiftUI

final class PolygonGroup: MKMultiPolygon {
    private(set) var role = CampusMapLayerRole.footprint

    convenience init(_ polygons: [MKPolygon], role: CampusMapLayerRole) {
        self.init(polygons)
        self.role = role
    }
}

final class LineGroup: MKMultiPolyline {
    private(set) var role = CampusMapLayerRole.wallLine
    private(set) var widthMeters = 0.0

    convenience init(_ lines: [MKPolyline], role: CampusMapLayerRole, widthMeters: Double) {
        self.init(lines)
        self.role = role
        self.widthMeters = widthMeters
    }
}

/// Lines retain their physical width as the map zooms, with a hairline floor.
final class MetricLineRenderer: MKOverlayRenderer {
    var color: CGColor
    private let linePath = CGMutablePath()
    private let width: CGFloat

    init(group: LineGroup, color: UIColor) {
        self.color = color.cgColor
        width = group.widthMeters * MKMapPointsPerMeterAtLatitude(group.coordinate.latitude)
        super.init(overlay: group)
        for line in group.polylines where line.pointCount > 1 {
            let points = line.points()
            linePath.move(to: point(for: points[0]))
            for index in 1..<line.pointCount { linePath.addLine(to: point(for: points[index])) }
        }
    }

    override func draw(_ mapRect: MKMapRect, zoomScale: MKZoomScale, in context: CGContext) {
        context.addPath(linePath)
        context.setStrokeColor(color)
        context.setLineCap(.round)
        context.setLineJoin(.round)
        context.setLineWidth(max(width, 0.5 / zoomScale))
        context.strokePath()
    }
}

final class FloorMark: NSObject, MKAnnotation {
    let id: String
    var place: CampusMapPlace? {
        switch record.kind {
        case let .entrance(id, _, _): .entrance(id: id)
        case let .room(id, _, _): .unit(id: id)
        case let .building(id, _): .building(id: id)
        case .amenity: nil
        }
    }
    let record: CampusMapMark
    @objc dynamic var coordinate: CLLocationCoordinate2D

    init(_ mark: CampusMapMark, coordinate: CLLocationCoordinate2D) {
        id = mark.id
        record = mark
        self.coordinate = coordinate
    }
}

/// MapKit hides crowded annotations by display priority. Visible room names draw above icons.
final class FloorMarkView: MKAnnotationView {
    static let reuse = "floor-mark"
    // Stack floor artwork occupies .min; its symbols sit just above it.
    private static let iconZPriority = MKAnnotationViewZPriority(rawValue: 1)
    private static let touchSide: CGFloat = 44
    private let label = UILabel()
    private let badge = UIImageView()

    override init(annotation: MKAnnotation?, reuseIdentifier: String?) {
        super.init(annotation: annotation, reuseIdentifier: reuseIdentifier)
        collisionMode = .rectangle
        canShowCallout = false
        isAccessibilityElement = true
        addSubview(label)
        addSubview(badge)
        badge.contentMode = .center
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    var activate: () -> Bool = { false }
    override func accessibilityActivate() -> Bool { activate() }

    func show(_ mark: FloorMark, traits: UITraitCollection, icons: FloorMapIcons) {
        annotation = mark
        let color = { (role: Color) in UIColor(role).resolvedColor(with: traits) }
        switch mark.record.kind {
        case let .room(_, name, highlighted):
            let font = UIFont.systemFont(ofSize: highlighted ? 13 : 10, weight: highlighted ? .bold : .medium)
            showName(name, font: UIFontMetrics(forTextStyle: .caption2).scaledFont(for: font, compatibleWith: traits),
                     ink: color(highlighted ? Theme.accent : Theme.muted), halo: color(Theme.surface))
            displayPriority = highlighted ? .required : .defaultLow
            // Building names use 500; selected rooms use 1000.
            zPriority = highlighted ? .max : MKAnnotationViewZPriority(rawValue: 750)
            accessibilityLabel = name
            accessibilityTraits = highlighted ? [.button, .selected] : .button
        case let .building(_, name):
            // Under the room labels: a building's own floor names it best.
            showName(name, font: .systemFont(ofSize: 11, weight: .semibold), ink: color(Theme.ink), halo: color(Theme.surface))
            displayPriority = MKFeatureDisplayPriority(rawValue: 200)
            zPriority = .defaultUnselected
            accessibilityLabel = name
            accessibilityTraits = .button
        case let .amenity(key, tone):
            showIcon(icons.amenity(key, tone: tone, traits: traits))
            displayPriority = switch tone {
            case .aed: .defaultHigh
            case .restroom: MKFeatureDisplayPriority(rawValue: 700)
            case .stay: MKFeatureDisplayPriority(rawValue: 650)
            case .passage: MKFeatureDisplayPriority(rawValue: 240)
            }
            zPriority = Self.iconZPriority
            accessibilityLabel = t("campusMap.amenity.\(key)")
            accessibilityTraits = .image
        case let .entrance(_, name, selected):
            showIcon(icons.entrance(selected: selected, traits: traits), touchSide: Self.touchSide)
            displayPriority = .required
            zPriority = Self.iconZPriority
            accessibilityLabel = name ?? t("campusMap.entrance")
            accessibilityTraits = selected ? [.button, .selected] : .button
        }
        selectedZPriority = zPriority
    }

    private func showName(_ name: String, font: UIFont, ink: UIColor, halo: UIColor) {
        badge.isHidden = true
        label.isHidden = false
        label.text = name
        label.font = font
        label.textColor = ink
        // Keep names legible across walls and the base map.
        label.layer.shadowColor = halo.cgColor
        label.layer.shadowOffset = .zero
        label.layer.shadowRadius = 2
        label.layer.shadowOpacity = 1
        label.sizeToFit()
        frame.size = label.bounds.size
        label.frame.origin = .zero
    }

    private func showIcon(_ image: UIImage, touchSide: CGFloat? = nil) {
        label.isHidden = true
        badge.isHidden = false
        badge.image = image
        let side = touchSide ?? image.size.width
        frame.size = CGSize(width: side, height: side)
        badge.frame = bounds
    }
}

extension CampusMapPolygon {
    var shape: MKPolygon {
        let rings = rings.map { $0.map(\.coordinate) }
        let holes = rings.dropFirst().map { MKPolygon(coordinates: $0, count: $0.count) }
        let outer = rings.first ?? []
        return MKPolygon(coordinates: outer, count: outer.count, interiorPolygons: Array(holes))
    }
}

extension CampusMapPoint {
    var coordinate: CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: latitude, longitude: longitude)
    }
}
