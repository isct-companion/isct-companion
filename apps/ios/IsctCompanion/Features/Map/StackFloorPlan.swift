import IsctCore
import MapKit
import SwiftUI

/// Keep the selected floor's paths in local metres. MapKit projects the four
/// corners at the floor's height; Core Animation moves the entire plan with them.
final class StackFloorPlan {
    let container = CALayer()
    let layer = CALayer()
    private let corners: [CampusMapPoint]
    private let size: CGSize
    let border = CAShapeLayer()
    private var pens: [(CAShapeLayer, CGFloat, CGFloat)] = []
    private let bounds: CampusMapBounds

    init(_ plan: CampusMapFloorPlan, outline: [CampusMapPolygon], traits: UITraitCollection) {
        bounds = plan.bounds
        let b = plan.bounds
        let longitudeScale = CampusMapStack.metresPerDegreeLongitude * cos((b.north + b.south) * .pi / 360)
        let latitudeScale = CampusMapStack.metresPerDegreeLatitude
        size = CGSize(width: (b.east - b.west) * longitudeScale, height: (b.north - b.south) * latitudeScale)
        corners = [(b.north, b.west), (b.north, b.east), (b.south, b.east), (b.south, b.west)].map {
            CampusMapPoint(latitude: $0.0, longitude: $0.1)
        }
        container.addSublayer(layer)
        container.addSublayer(border)
        layer.anchorPoint = .zero
        layer.bounds = CGRect(origin: .zero, size: size)
        func point(_ p: CampusMapPoint) -> CGPoint {
            CGPoint(x: (p.longitude - b.west) * longitudeScale, y: (b.north - p.latitude) * latitudeScale)
        }
        func append(_ line: [CampusMapPoint], to path: CGMutablePath, closed: Bool) {
            guard let first = line.first else { return }
            path.move(to: point(first))
            for p in line.dropFirst() { path.addLine(to: point(p)) }
            if closed { path.closeSubpath() }
        }
        func add(_ polygons: [CampusMapPolygon], _ lines: [[CampusMapPoint]], fill: UIColor?,
                 ink: UIColor?, width: CGFloat, minimum: CGFloat) {
            let path = CGMutablePath()
            for polygon in polygons { for ring in polygon.rings { append(ring, to: path, closed: true) } }
            for line in lines { append(line, to: path, closed: false) }
            let shape = CAShapeLayer()
            shape.path = path
            shape.fillRule = .evenOdd
            shape.fillColor = fill?.cgColor
            shape.strokeColor = ink?.cgColor
            shape.lineJoin = .round
            layer.addSublayer(shape)
            if ink != nil { pens.append((shape, width, minimum)) }
        }
        let color = { (role: Color) in UIColor(role).resolvedColor(with: traits) }
        add(outline, [], fill: color(Theme.surface), ink: nil, width: 0, minimum: 0)
        border.fillColor = nil
        border.strokeColor = color(Theme.accent).cgColor
        border.lineJoin = .round
        for group in plan.layers {
            switch group.role {
            case .classroom:
                add(group.polygons, [], fill: color(Theme.surface2), ink: color(Theme.accent), width: 0, minimum: 0.7)
            case .highlight:
                add(group.polygons, [], fill: color(Theme.accent).withAlphaComponent(0.35),
                    ink: color(Theme.accent), width: 0, minimum: 1.5)
            case .detailLine, .wallLine:
                let wall = group.role == .wallLine
                add([], group.lines, fill: nil, ink: color(wall ? Theme.ink : Theme.muted),
                    width: group.widthM, minimum: wall ? 0.7 : 0.35)
            default: continue
            }
        }
    }

    /// Invert the displayed floor plane, including its height and perspective.
    func hit(_ at: CGPoint, in parent: CALayer) -> CampusMapStackHit? {
        guard !layer.isHidden else { return nil }
        let local = layer.convert(at, from: parent)
        guard local.x.isFinite, local.y.isFinite else { return nil }
        let point = CampusMapPoint(
            latitude: bounds.north - local.y / size.height * (bounds.north - bounds.south),
            longitude: bounds.west + local.x / size.width * (bounds.east - bounds.west))
        return .floor(point: point)
    }

    /// Core Animation accepts a projective matrix, but has no four-point
    /// constructor. Map our local rectangle exactly onto its projected quadrilateral.
    func place(using sight: StackSight, height: Double) {
        layer.isHidden = true
        let q = corners.compactMap { sight.at($0, height: height) }
        guard q.count == 4, size.width > 0, size.height > 0 else { return }
        let (a, b, c, d) = (q[0], q[1], q[2], q[3])
        let dx1 = b.x - c.x, dx2 = d.x - c.x, dx3 = a.x - b.x + c.x - d.x
        let dy1 = b.y - c.y, dy2 = d.y - c.y, dy3 = a.y - b.y + c.y - d.y
        let det = dx1 * dy2 - dx2 * dy1
        guard det != 0 else { return }
        let g = (dx3 * dy2 - dx2 * dy3) / det
        let h = (dx1 * dy3 - dx3 * dy1) / det
        var m = CATransform3DIdentity
        m.m11 = (b.x - a.x + g * b.x) / size.width
        m.m12 = (b.y - a.y + g * b.y) / size.width
        m.m21 = (d.x - a.x + h * d.x) / size.height
        m.m22 = (d.y - a.y + h * d.y) / size.height
        m.m14 = g / size.width
        m.m24 = h / size.height
        m.m41 = a.x
        m.m42 = a.y
        layer.transform = m
        layer.isHidden = false
        let scale = hypot(b.x - a.x, b.y - a.y) / size.width
        for (pen, width, minimum) in pens { pen.lineWidth = max(width, minimum / scale) }
    }
}
