import IsctCore
import IsctWidgets
import MapKit
import SwiftUI

/// The floor plates and the selected indoor plan. The native picker handles selection.
final class StackOverlayView: MKAnnotationView {
    private weak var map: MKMapView?
    private var scene: CampusMapScene?
    private var drawing: StackFloorPlan?
    private var drawnFloor: String?
    private var drawnHash: String?
    private var drawnHighlight: String?

    // The same even-odd paths that UIKit last painted, including courtyard holes.
    private var activePaths: [UIBezierPath] = []
    private var coveredPaths: [UIBezierPath] = []
    private var paintedRevision: UInt64?

    func hit(_ at: CGPoint) -> CampusMapIntent? {
        guard let map, let scene, let drawnFloor, !isHidden, paintedRevision == scene.revision else { return nil }
        let onFloor = activePaths.contains { $0.contains(at) }
        let hit: CampusMapStackHit
        if onFloor, let floor = drawing?.hit(at, in: layer) {
            hit = floor
        } else if onFloor || coveredPaths.contains(where: { $0.contains(at) }) {
            hit = .covered
        } else {
            let coordinate = map.convert(at, toCoordinateFrom: self)
            hit = CLLocationCoordinate2DIsValid(coordinate)
                ? .ground(point: CampusMapPoint(latitude: coordinate.latitude, longitude: coordinate.longitude))
                : .covered
        }
        return .stackTap(levelId: drawnFloor, hit: hit)
    }
    private var drawnTraits: UITraitCollection?

    func invalidatePlanAppearance() { drawnTraits = nil }

    override init(annotation: MKAnnotation?, reuseIdentifier: String?) {
        super.init(annotation: annotation, reuseIdentifier: reuseIdentifier)
        // The floor artwork is underneath all symbols and occupies no collision space.
        collisionMode = .none
        displayPriority = .required
        zPriority = .min
        selectedZPriority = .min
        isEnabled = false
        isOpaque = false
        backgroundColor = .clear
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        contentMode = .redraw
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func show(_ scene: CampusMapScene, on map: MKMapView) {
        self.scene = scene
        self.map = map
        if bounds.size != map.bounds.size { bounds.size = map.bounds.size }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        if let floor = scene.levels.first(where: { $0.plan != nil }), let plan = floor.plan {
            let highlight = plan.layers.first { $0.role == .highlight }?.id
            if drawnFloor != floor.id || drawnHash != scene.dataHash || drawnHighlight != highlight || drawnTraits != traitCollection {
                drawing?.container.removeFromSuperlayer()
                let fresh = StackFloorPlan(plan, outline: floor.outline, traits: traitCollection)
                drawnHighlight = highlight
                // Placed for the camera now, before it replaces the last
                // plan: added unplaced, it showed flat at the corner until
                // the next draw, and the floor flickered on a new room.
                if let sight = StackSight(map: map, in: self) {
                    fresh.container.frame = bounds
                    fresh.place(using: sight, height: floor.baseM)
                }
                layer.addSublayer(fresh.container)
                drawing = fresh
                drawnFloor = floor.id
                drawnHash = scene.dataHash
                drawnTraits = traitCollection
            }
        }
        setNeedsDisplay()
    }

    override func draw(_ rect: CGRect) {
        paintedRevision = nil
        activePaths.removeAll(keepingCapacity: true)
        coveredPaths.removeAll(keepingCapacity: true)
        guard let map, let scene, let sight = StackSight(map: map, in: self) else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        if let level = scene.levels.first(where: { $0.id == drawnFloor }), let drawing {
            drawing.container.frame = bounds
            drawing.place(using: sight, height: level.baseM)
        }
        let color = { (role: Color) in UIColor(role).resolvedColor(with: self.traitCollection) }
        let entrance = t("campusMap.entrance")
        let font = UIFont.preferredFont(forTextStyle: .caption2)
        func plate(_ polygons: [CampusMapPolygon], height: Double, fill: UIColor, edge: UIColor, dashed: Bool, selected: Bool = false) -> CGPoint? {
            var label: CGPoint?
            for polygon in polygons {
                let path = UIBezierPath()
                path.usesEvenOddFillRule = true
                for ring in polygon.rings {
                    let points = ring.compactMap { sight.at($0, height: height) }
                    guard points.count == ring.count, let first = points.first else { continue }
                    path.move(to: first)
                    for point in points.dropFirst() { path.addLine(to: point) }
                    path.close()
                    if let right = points.max(by: { $0.x < $1.x }), right.x > (label?.x ?? -.infinity) {
                        label = right
                    }
                }
                if selected { activePaths.append(path) } else { coveredPaths.append(path) }
                if selected, let drawing, !drawing.layer.isHidden { continue }
                fill.setFill()
                path.fill()
                edge.setStroke()
                if dashed { path.setLineDash([4, 3], count: 2, phase: 0) }
                path.stroke()
            }
            return label
        }
        for level in scene.levels.reversed() {
            if level.street {
                _ = plate(scene.stackGround, height: 0, fill: color(Theme.bg).withAlphaComponent(IsctTokens.mapContextFill),
                          edge: color(Theme.line).withAlphaComponent(IsctTokens.mapContextInk), dashed: false)
            }
            let selected = level.id == scene.levelId
            let edge = selected ? color(Theme.accent) : color(Theme.muted).withAlphaComponent(IsctTokens.mapContextInk)
            let at = plate(level.outline, height: level.baseM, fill: color(Theme.surface).withAlphaComponent(selected ? 1 : IsctTokens.mapContextFill),
                           edge: edge, dashed: !level.hasPlan || level.baseM < 0, selected: selected)
            if selected, let drawing {
                let perimeter = CGMutablePath()
                for path in activePaths { perimeter.addPath(path.cgPath) }
                drawing.border.path = perimeter
                drawing.border.isHidden = drawing.layer.isHidden
                drawing.border.lineDashPattern = level.baseM < 0 ? [4, 3] : nil
            }
            if let at {
                let name = level.entered ? "\(level.name) · \(entrance)" : level.name
                let text = NSAttributedString(string: name, attributes: [.font: font, .foregroundColor: edge])
                text.draw(at: at)
                coveredPaths.append(UIBezierPath(rect: CGRect(origin: at, size: text.size())))
            }
        }
        paintedRevision = scene.revision
    }
}

/// Calls `tick` once a frame while started, so the stack keeps up with a
/// camera MapKit animates. The display link holds this, not its owner.
final class StackTicker: NSObject {
    var tick: () -> Void = {}
    private var link: CADisplayLink?

    func start() {
        guard link == nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(step))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    func stop() {
        link?.invalidate()
        link = nil
    }

    @objc private func step() { tick() }
}
