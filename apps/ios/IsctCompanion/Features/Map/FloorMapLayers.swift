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
    let coordinate: CLLocationCoordinate2D

    init(_ mark: CampusMapMark) {
        id = mark.id
        record = mark
        coordinate = mark.point.coordinate
    }
}

/// MapKit drops colliding marks as the map zooms out, building names first;
/// highlighted rooms and entrances remain visible. A room mark selects its room; an entrance mark
/// is 44 pt to touch around its 28 pt badge.
final class FloorMarkView: MKAnnotationView {
    static let reuse = "floor-mark"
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
            badge.isHidden = true
            label.isHidden = false
            label.text = name
            label.font = .systemFont(ofSize: highlighted ? 13 : 10, weight: highlighted ? .bold : .medium)
            label.textColor = color(highlighted ? Theme.accent : Theme.muted)
            label.layer.shadowOpacity = 0
            label.sizeToFit()
            frame.size = label.bounds.size
            label.frame.origin = .zero
            displayPriority = highlighted ? .required : .defaultLow
            zPriority = highlighted ? .max : .defaultUnselected
            accessibilityLabel = name
            accessibilityTraits = highlighted ? [.button, .selected] : .button
        case let .building(_, name):
            // Under the room labels: a building's own floor names it best.
            badge.isHidden = true
            label.isHidden = false
            label.text = name
            label.font = .systemFont(ofSize: 11, weight: .semibold)
            label.textColor = color(Theme.ink)
            // A halo in the surface colour keeps the name readable on the base map.
            label.layer.shadowColor = color(Theme.surface).cgColor
            label.layer.shadowOffset = .zero
            label.layer.shadowRadius = 2
            label.layer.shadowOpacity = 1
            label.sizeToFit()
            frame.size = label.bounds.size
            label.frame.origin = .zero
            displayPriority = MKFeatureDisplayPriority(rawValue: 200)
            zPriority = .defaultUnselected
            accessibilityLabel = name
            accessibilityTraits = .button
        case let .amenity(key, tone):
            // A white glyph on a badge of its class's colour; stairs and
            // elevators are smaller and give way first, under room labels.
            let passage = tone == .passage
            showIcon(icons.amenity(key, tone: tone, traits: traits))
            displayPriority = Self.priority(for: tone)
            zPriority = passage ? .min : .defaultUnselected
            accessibilityLabel = t("campusMap.amenity.\(key)")
            accessibilityTraits = .image
        case let .entrance(_, name, selected):
            showIcon(icons.entrance(selected: selected, traits: traits), touchSide: Self.touchSide)
            displayPriority = .required
            zPriority = selected ? .max : .defaultSelected
            accessibilityLabel = name ?? t("campusMap.entrance")
            accessibilityTraits = selected ? [.button, .selected] : .button
        }
    }

    private func showIcon(_ image: UIImage, touchSide: CGFloat? = nil) {
        label.isHidden = true
        badge.isHidden = false
        badge.image = image
        let side = touchSide ?? image.size.width
        frame.size = CGSize(width: side, height: side)
        badge.frame = bounds
    }

    /// Core lists tones most important first; MapKit keeps the higher one.
    private static func priority(for tone: CampusMapAmenityTone) -> MKFeatureDisplayPriority {
        switch tone {
        case .aed: .defaultHigh
        case .restroom: MKFeatureDisplayPriority(rawValue: 700)
        case .stay: MKFeatureDisplayPriority(rawValue: 650)
        // Under the room labels (250), over the building names (200).
        case .passage: MKFeatureDisplayPriority(rawValue: 240)
        }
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
