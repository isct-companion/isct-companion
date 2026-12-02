import IsctCore
import MapKit
import SwiftUI

/// The floor plates and the selected indoor plan. The native picker handles selection.
final class StackOverlayView: UIView {
    private weak var map: MKMapView?
    private var scene: CampusMapScene?
    private var drawing: StackFloorPlan?
    private var drawnFloor: String?
    private var drawnHash: String?
    private var drawnHighlight: String?
    var activate: (String, String) -> Void = { _, _ in }

    func hit(_ at: CGPoint) -> CampusMapIntent? {
        guard let drawnFloor, !isHidden else { return nil }
        return drawing?.hit(at, in: layer, level: drawnFloor) ?? .planTap(levelId: drawnFloor, point: nil, unitId: nil)
    }
    private var drawnTraits: UITraitCollection?

    func invalidatePlanAppearance() { drawnTraits = nil }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        backgroundColor = .clear
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        autoresizingMask = [.flexibleWidth, .flexibleHeight]
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func show(_ scene: CampusMapScene?, on map: MKMapView, visible: CGRect) {
        self.scene = scene
        self.map = map
        isHidden = scene?.stacked != true
        guard !isHidden, let scene else {
            drawing?.layer.removeFromSuperlayer()
            drawing?.labelLayer.removeFromSuperlayer()
            drawing = nil
            accessibilityElements = nil
            drawnFloor = nil
            return
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        if let floor = scene.levels.first(where: { $0.plan != nil }), let plan = floor.plan {
            let highlight = plan.layers.first { $0.role == .highlight }?.id
            if drawnFloor != floor.id || drawnHash != scene.dataHash || drawnHighlight != highlight || drawnTraits != traitCollection {
                drawing?.layer.removeFromSuperlayer()
                drawing?.labelLayer.removeFromSuperlayer()
                let floorID = floor.id
                let hash = scene.dataHash
                let fresh = StackFloorPlan(plan, outline: floor.outline, in: self) { [weak self] unit in
                    guard let self, drawnFloor == floorID, drawnHash == hash else { return false }
                    activate(unit, floorID)
                    return true
                }
                drawnHighlight = highlight
                layer.addSublayer(fresh.layer)
                layer.addSublayer(fresh.labelLayer)
                drawing = fresh
                drawnFloor = floor.id
                drawnHash = scene.dataHash
                drawnTraits = traitCollection
            }
            if let sight = StackSight(map: map, in: self) {
                drawing?.place(using: sight, height: floor.baseM, in: convert(visible, from: map))
                accessibilityElements = drawing?.visibleElements
            }
        }
        setNeedsDisplay()
    }

    override func draw(_ rect: CGRect) {
        guard let map, let scene, let sight = StackSight(map: map, in: self) else { return }
        let color = { (role: Color) in UIColor(role).resolvedColor(with: self.traitCollection) }
        let entrance = t("campusMap.entrance")
        let font = UIFont.preferredFont(forTextStyle: .caption2)
        func plate(_ polygons: [CampusMapPolygon], height: Double, fill: UIColor, edge: UIColor, dashed: Bool) -> CGPoint? {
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
                _ = plate(scene.stackGround, height: 0, fill: color(Theme.bg).withAlphaComponent(0.35),
                          edge: color(Theme.line), dashed: false)
            }
            let selected = level.id == scene.levelId
            let edge = color(selected || level.street ? Theme.accent : Theme.muted)
            let at = plate(level.outline, height: level.baseM, fill: color(Theme.surface).withAlphaComponent(selected ? 0.8 : 0.25),
                           edge: edge, dashed: !level.hasPlan || level.baseM < 0)
            if let at {
                let name = level.entered ? "\(level.name) · \(entrance)" : level.name
                (name as NSString).draw(at: at, withAttributes: [.font: font, .foregroundColor: edge])
            }
        }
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
