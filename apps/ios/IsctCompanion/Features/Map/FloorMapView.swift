import IsctCore
import MapKit
import SwiftUI

/// The part of the map the page's own controls leave, in window
/// coordinates: under the search bar (and the results), over the card,
/// beside the leading column, and the control rail's leading edge. The rail
/// stays reserved when a floor picker is not shown.
struct CampusMapChrome: Equatable {
    static let controlSide: CGFloat = 44
    static let controlGap: CGFloat = Theme.space4
    static let pageInset: CGFloat = Theme.space6
    /// The compass, at the top of the rail.
    static let railHeaderHeight = controlSide + controlGap

    var top: CGFloat = 0
    var bottom: CGFloat = .greatestFiniteMagnitude
    var leading: CGFloat = 0
    var trailing: CGFloat?
    /// The request a completed panel layout pass measured these edges for.
    var layout: CampusMapLayoutRequest?
}

/// The narrow window's card heights: its title alone, its content up to
/// half the window, or up to the search bar.
enum CampusMapCardDetent: CaseIterable, Hashable {
    case peek, fit, full
}

/// What the map waits on before an explicit framing: the framing itself and
/// the panels it is shown beside.
struct CampusMapLayoutRequest: Equatable {
    let framing: UInt64
    let keyboardVisible: Bool
    let searching: Bool
    /// The card's content height while it shows, and where it rests.
    let card: CGFloat?
    let detent: CampusMapCardDetent
    /// A finger is pulling the card: the visible part is moving.
    let dragging: Bool
    /// The panels sit in a column along the leading edge.
    let wide: Bool

    var canFrame: Bool { !keyboardVisible && !dragging }
}

/// UIKit is asked to lay out after every request update, even at an equal
/// size. Geometry-change callbacks cannot acknowledge an unchanged frame.
struct CampusMapPanelLayoutProbe: UIViewRepresentable {
    let request: CampusMapLayoutRequest
    let onLayout: (CampusMapLayoutRequest, CGRect) -> Void

    func makeUIView(context: Context) -> PanelLayoutView { PanelLayoutView() }

    func updateUIView(_ view: PanelLayoutView, context: Context) {
        view.request = request
        view.onLayout = onLayout
        view.setNeedsLayout()
    }

    final class PanelLayoutView: UIView {
        var request: CampusMapLayoutRequest?
        var onLayout: ((CampusMapLayoutRequest, CGRect) -> Void)?

        override func layoutSubviews() {
            super.layoutSubviews()
            guard let request, window != nil else { return }
            // Publish after the containing SwiftUI layout has finished, not
            // while it is updating its native views or measuring the panel.
            DispatchQueue.main.async { [weak self] in
                guard let self, window != nil, self.request == request else { return }
                onLayout?(request, convert(bounds, to: nil))
            }
        }
    }
}

/// Apple's base map with Core's scene drawn over it by role. Core decides
/// every layer and mark; this view only batches and paints them, moves the
/// camera where Core frames, and reports the person's own moves of it over
/// the part of the map the controls leave visible. In the stack it is seen
/// at an angle, and the floors are drawn over the map (`StackOverlayView`).
struct FloorMapView: UIViewRepresentable {
    let scene: CampusMapScene?
    let chrome: CampusMapChrome
    let layoutRequest: CampusMapLayoutRequest
    let showsPosition: Bool
    /// Rises each time the person asks where they are; the next position
    /// MapKit has goes to `onLocated` once, and Core picks the building.
    let locates: Int
    /// Rises with each floor picked in the picker: that floor change
    /// cross-fades, while one the camera causes is drawn as it comes.
    let levelPicks: Int
    /// Where the camera settled after the person moved it. A move of this
    /// view's own, for a framing, is never reported: Core does not wait for
    /// it to land.
    let onCamera: (CampusMapCamera) -> Void
    /// A confirmed tap, its floor, scale, and the native symbol actually hit.
    let onTap: (CampusMapIntent) -> Void
    let onSelect: (CampusMapPlace, String?) -> Void
    let onLocated: (CampusMapPoint) -> Void

    /// Room between the visible part's edges and what a framing shows.
    private static let framingMargin: CGFloat = 16

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> MeasuredMapView {
        let map = MeasuredMapView()
        // MapKit's default camera would show before Core and the panel are ready.
        map.alpha = 0
        let coordinator = context.coordinator
        let configuration = MKStandardMapConfiguration(elevationStyle: .flat, emphasisStyle: .muted)
        configuration.pointOfInterestFilter = .excludingAll
        map.preferredConfiguration = configuration
        map.isPitchEnabled = false
        map.showsCompass = false
        // Framing uses edgePadding only. Changing MapKit's layout margins
        // also changes its camera alignment, even without a new Core command.
        map.layoutMargins = .zero
        // Safe areas are included explicitly in visible(in:).
        map.insetsLayoutMarginsFromSafeArea = false
        map.delegate = coordinator
        map.register(FloorMarkView.self, forAnnotationViewWithReuseIdentifier: FloorMarkView.reuse)
        // Wait for UIKit to distinguish a single tap from MapKit’s zoom gesture.
        let double = UITapGestureRecognizer(target: coordinator, action: #selector(Coordinator.doubleTapped(_:)))
        double.numberOfTapsRequired = 2
        double.cancelsTouchesInView = false
        double.delaysTouchesEnded = false
        double.delegate = coordinator
        let tap = UITapGestureRecognizer(target: coordinator, action: #selector(Coordinator.tapped(_:)))
        tap.cancelsTouchesInView = false
        tap.delegate = coordinator
        tap.require(toFail: double)
        tap.delaysTouchesBegan = false
        tap.delaysTouchesEnded = false
        map.addGestureRecognizer(double)
        map.addGestureRecognizer(tap)
        // MapKit has no public camera-change reason. Observe contacts with
        // our own passive recognizer instead of inspecting its view tree.
        let contact = MapContactRecognizer(target: coordinator, action: #selector(Coordinator.contactChanged(_:)))
        contact.cancelsTouchesInView = false
        contact.delaysTouchesBegan = false
        contact.delaysTouchesEnded = false
        contact.delegate = coordinator
        map.addGestureRecognizer(contact)
        coordinator.contact = contact
        coordinator.ticker.tick = { [weak coordinator, weak map] in
            guard let coordinator, let map else { return }
            coordinator.raise(map)
        }
        let compass = MKCompassButton(mapView: map)
        compass.compassVisibility = .adaptive
        map.addSubview(compass)
        coordinator.compass = compass
        map.laidOut = { [weak coordinator, weak map] in
            guard let coordinator, let map else { return }
            coordinator.layOut(map)
            coordinator.applyFraming(to: map)
            coordinator.raise(map)
        }
        return map
    }

    func updateUIView(_ map: MeasuredMapView, context: Context) {
        let coordinator = context.coordinator
        coordinator.onCamera = onCamera
        coordinator.onTap = onTap
        coordinator.onSelect = onSelect
        coordinator.animatesCamera = !context.environment.accessibilityReduceMotion
        coordinator.chrome = chrome
        coordinator.layoutRequest = layoutRequest
        coordinator.layOut(map)
        if map.showsUserLocation != showsPosition { map.showsUserLocation = showsPosition }
        coordinator.onLocated = onLocated
        if locates != coordinator.locates {
            coordinator.locates = locates
            coordinator.locating = true
            coordinator.deliverPosition(map)
        }
        let appearance = "\(context.environment.colorScheme)|\(context.environment.isctTheme)|\(context.environment.dynamicTypeSize)"
        coordinator.prepareAppearance(appearance, on: map)
        if coordinator.stackScene?.dataHash != scene?.dataHash {
            coordinator.draw([CampusMapMark](), on: map)
        }
        // The pick lands with a later scene: fade once its floor is drawn.
        if levelPicks != coordinator.levelPicks {
            coordinator.levelPicks = levelPicks
            coordinator.fadesNextFloor = !context.environment.accessibilityReduceMotion
        }
        if coordinator.drawnPage != scene?.page || coordinator.drawnRevision != scene?.revision {
            if coordinator.fadesNextFloor {
                coordinator.fadesNextFloor = false
                if scene?.levelId != coordinator.levelId { coordinator.crossFade(map) }
            }
            coordinator.draw(scene?.layers ?? [], on: map)
            if scene?.stacked != true { coordinator.draw(scene?.marks ?? [], on: map) }
            coordinator.drawnPage = scene?.page
            coordinator.drawnRevision = scene?.revision
        }
        coordinator.levelId = scene?.levelId
        if let framing = scene?.framing,
            framing.key > coordinator.appliedFraming,
            framing.key != coordinator.pendingFraming?.key
        {
            coordinator.pendingFraming = framing
        }
        coordinator.stackScene = scene
        coordinator.tilt(map, stacked: scene?.stacked == true)
        coordinator.applyFraming(to: map)
        coordinator.raise(map)
    }

    final class Coordinator: NSObject, MKMapViewDelegate, UIGestureRecognizerDelegate {
        var onCamera: (CampusMapCamera) -> Void = { _ in }
        var onTap: (CampusMapIntent) -> Void = { _ in }
        var onSelect: (CampusMapPlace, String?) -> Void = { _, _ in }
        var animatesCamera = true
        var chrome = CampusMapChrome()
        var layoutRequest: CampusMapLayoutRequest?
        var locates = 0
        /// A position was asked for and has not been delivered yet.
        var locating = false
        var onLocated: (CampusMapPoint) -> Void = { _ in }
        var levelPicks = 0
        var fadesNextFloor = false
        var levelId: String?
        var drawnPage: UInt64?
        var drawnRevision: UInt64?
        var appliedFraming: UInt64 = 0
        var pendingFraming: CampusMapFraming?
        weak var compass: MKCompassButton?
        weak var contact: MapContactRecognizer?
        private let stackAnchor = MKPointAnnotation()
        private weak var stackView: StackOverlayView?
        /// The scene drawn, for the stack, which follows the camera.
        var stackScene: CampusMapScene?
        let ticker = StackTicker()
        /// The camera is tilted for the stack.
        private(set) var stacked = false
        /// Where the centre of the view was on the ground when the person's
        /// touch began: in the stack, a turn or tilt that leaves it in place
        /// is no move to another building.
        private var movedFrom: CLLocationCoordinate2D?
        private var startCamera: MKMapCamera?
        private var tapRevision: UInt64?
        private var touchedPlan: CampusMapIntent?
        private var touchedMark: FloorMark?
        /// The framing this view is moving the camera for: a move made
        /// meanwhile is not the person's, unless a finger interrupts it.
        /// Native animations run one at a time; a newer framing waits while
        /// the current move settles.
        private var activeFraming: UInt64?
        private var announced = false
        private var appearance: String?
        private var icons = FloorMapIcons()
        private var overlays: [String: MKOverlay] = [:]
        private var marks: [String: FloorMark] = [:]

        deinit { ticker.stop() }

        // MARK: Visible part

        /// The map less the page's controls, in the map's own points.
        func visible(in map: MKMapView) -> CGRect {
            let bounds = map.bounds
            let inMap = { (point: CGPoint) in map.window == nil ? point : map.convert(point, from: nil) }
            let top = max(inMap(CGPoint(x: 0, y: chrome.top)).y, bounds.minY + map.safeAreaInsets.top)
            let bottom = min(inMap(CGPoint(x: 0, y: min(chrome.bottom, 1e6))).y, bounds.maxY - map.safeAreaInsets.bottom)
            let trailing = chrome.trailing.map { min(inMap(CGPoint(x: $0, y: 0)).x, bounds.maxX) } ?? bounds.maxX
            let leading = max(inMap(CGPoint(x: chrome.leading, y: 0)).x, bounds.minX + map.safeAreaInsets.left)
            let right = min(trailing, bounds.maxX - map.safeAreaInsets.right)
            return CGRect(
                x: leading, y: top,
                width: max(right - leading, 1), height: max(bottom - top, 1))
        }

        /// The compass sits at the top of the same rail as the floor picker.
        func layOut(_ map: MKMapView) {
            guard map.bounds.width > 0, map.bounds.height > 0 else { return }
            let side = CampusMapChrome.controlSide
            let x = map.bounds.maxX - map.safeAreaInsets.right - side - CampusMapChrome.pageInset
            // At the top of the map's open part, under the search bar.
            let open = map.window == nil ? chrome.top : map.convert(CGPoint(x: 0, y: chrome.top), from: nil).y
            let compassY = max(open, map.bounds.minY + map.safeAreaInsets.top)
            compass?.frame = CGRect(x: x, y: compassY, width: side, height: side)
        }

        // MARK: Framing

        func applyFraming(to map: MKMapView) {
            guard let layoutRequest, layoutRequest.canFrame, chrome.layout == layoutRequest,
                let framing = pendingFraming, framing.key == layoutRequest.framing,
                activeFraming == nil, contact?.fingersDown != true, chrome.trailing != nil,
                map.window != nil
            else { return }
            let viewport = visible(in: map)
            let minSide = 2 * FloorMapView.framingMargin
            guard viewport.width > minSide, viewport.height > minSide else { return }
            let animated = appliedFraming != 0 && animatesCamera
            pendingFraming = nil
            if framing.reveal {
                reveal(framing, in: viewport, on: map, animated: animated)
            } else {
                frame(framing, in: viewport, on: map, animated: animated)
            }
        }

        /// Pans the least that brings the bounds inside the visible part,
        /// keeping the zoom; centres them when they are larger than it.
        private func reveal(_ framing: CampusMapFraming, in visible: CGRect, on map: MKMapView, animated: Bool) {
            let bounds = framing.bounds
            let corners = [
                (bounds.north, bounds.west), (bounds.north, bounds.east),
                (bounds.south, bounds.east), (bounds.south, bounds.west),
            ].map { map.convert(CLLocationCoordinate2D(latitude: $0.0, longitude: $0.1), toPointTo: map) }
            let xs = corners.map(\.x), ys = corners.map(\.y)
            let target = CGRect(
                x: xs.min() ?? 0, y: ys.min() ?? 0,
                width: (xs.max() ?? 0) - (xs.min() ?? 0), height: (ys.max() ?? 0) - (ys.min() ?? 0))
            let room = visible.insetBy(dx: FloorMapView.framingMargin, dy: FloorMapView.framingMargin)
            let shift = { (low: CGFloat, high: CGFloat, from: CGFloat, to: CGFloat) -> CGFloat in
                if high - low > to - from { return (low + high) / 2 - (from + to) / 2 }
                if low < from { return low - from }
                if high > to { return high - to }
                return 0
            }
            let dx = shift(target.minX, target.maxX, room.minX, room.maxX)
            let dy = shift(target.minY, target.maxY, room.minY, room.maxY)
            appliedFraming = framing.key
            activeFraming = framing.key
            announced = false
            if dx != 0 || dy != 0 {
                if map.userTrackingMode != .none { map.setUserTrackingMode(.none, animated: false) }
                let center = map.convert(map.centerCoordinate, toPointTo: map)
                let moved = map.convert(CGPoint(x: center.x + dx, y: center.y + dy), toCoordinateFrom: map)
                map.setCenter(moved, animated: animated)
            }
            DispatchQueue.main.async { [weak self, weak map] in
                guard let self, let map, activeFraming == framing.key, !announced else { return }
                finishFraming(on: map)
            }
        }

        /// The floor shown now fades out over the one drawn next, which
        /// MapKit renders in tiles a moment later. Only a floor picked from
        /// the picker fades, when no finger moves the map under the picture.
        func crossFade(_ map: MKMapView) {
            guard contact?.fingersDown != true, map.alpha > 0,
                let picture = map.snapshotView(afterScreenUpdates: false)
            else { return }
            picture.isUserInteractionEnabled = false
            picture.frame = map.bounds
            // Over the floor but under the native controls.
            if let compass { map.insertSubview(picture, belowSubview: compass) } else { map.addSubview(picture) }
            UIView.animate(withDuration: 0.18, delay: 0.04, options: [.curveEaseOut, .allowUserInteraction]) {
                picture.alpha = 0
            } completion: { _ in
                picture.removeFromSuperview()
            }
        }

        private func frame(_ framing: CampusMapFraming, in visible: CGRect, on map: MKMapView, animated: Bool) {
            let first = appliedFraming == 0
            let bounds = framing.bounds
            let corner = MKMapPoint(CLLocationCoordinate2D(latitude: bounds.north, longitude: bounds.west))
            let opposite = MKMapPoint(CLLocationCoordinate2D(latitude: bounds.south, longitude: bounds.east))
            let rect = MKMapRect(
                x: min(corner.x, opposite.x), y: min(corner.y, opposite.y),
                width: abs(opposite.x - corner.x), height: abs(opposite.y - corner.y))
            let margin = FloorMapView.framingMargin
            let padding = UIEdgeInsets(
                top: visible.minY + margin, left: visible.minX + margin,
                bottom: map.bounds.maxY - visible.maxY + margin,
                right: map.bounds.maxX - visible.maxX + margin)
            if map.userTrackingMode != .none { map.setUserTrackingMode(.none, animated: false) }
            appliedFraming = framing.key
            activeFraming = framing.key
            announced = false
            // The stack is framed at its angle, and a floor after it from
            // above again; MapKit fits a box only from above.
            let pitch = stacked ? CampusMapStack.pitch : 0
            if pitch > 0 || map.camera.pitch > 0.5 {
                // A first framing puts the camera on campus from above, which
                // gives the map's scale to work the angle out from.
                if first { map.setVisibleMapRect(rect, edgePadding: padding, animated: false) }
                if let camera = angledCamera(bounds, in: visible, on: map, pitch: pitch) {
                    map.setCamera(camera, animated: animated)
                } else {
                    map.setVisibleMapRect(rect, edgePadding: padding, animated: animated)
                }
            } else {
                map.setVisibleMapRect(rect, edgePadding: padding, animated: animated)
            }
            // A no-op framing need not produce region callbacks. Give MapKit
            // the current update before acknowledging it, rather than assuming
            // callbacks must occur synchronously inside setVisibleMapRect.
            DispatchQueue.main.async { [weak self, weak map] in
                guard let self, let map, activeFraming == framing.key, !announced else { return }
                finishFraming(on: map)
            }
        }

        /// A camera at `pitch` that shows the bounds, and in the stack its
        /// lowest and highest floors, in the visible part, keeping the map's
        /// heading.
        private func angledCamera(
            _ bounds: CampusMapBounds, in visible: CGRect, on map: MKMapView, pitch: CLLocationDegrees
        ) -> MKMapCamera? {
            // The focal length, from the map's scale across the centre of
            // the view, which is the camera's distance over it.
            let centre = CGPoint(x: map.bounds.midX, y: map.bounds.midY)
            let span: CGFloat = 100
            let here = map.convert(centre, toCoordinateFrom: map)
            let across = map.convert(CGPoint(x: centre.x + span, y: centre.y), toCoordinateFrom: map)
            let metresPerPoint = MKMapPoint(here).distance(to: MKMapPoint(across)) / Double(span)
            let distance = map.camera.centerCoordinateDistance
            guard metresPerPoint > 0, distance > 0 else { return nil }
            let floors = stacked ? stackScene?.levels ?? [] : []
            let heights = [floors.first?.baseM ?? 0, floors.last?.baseM ?? 0]
            let margin = FloorMapView.framingMargin
            guard
                let fit = StackFraming.fit(
                    bounds, heights: heights, focal: distance / metresPerPoint, view: map.bounds.size,
                    room: visible.insetBy(dx: margin, dy: margin), pitch: pitch, heading: map.camera.heading)
            else { return nil }
            return MKMapCamera(
                lookingAtCenter: fit.center, fromDistance: fit.distance, pitch: pitch, heading: map.camera.heading)
        }

        /// The stack is seen at an angle and may be turned and tilted; a
        /// single floor is seen from above. A framing for this scene sets
        /// the angle itself; otherwise the camera tilts where it is. Either
        /// is this view's own move, which is reported to no one.
        func tilt(_ map: MKMapView, stacked: Bool) {
            guard stacked != self.stacked else { return }
            self.stacked = stacked
            if stacked {
                stackAnchor.coordinate = map.centerCoordinate
                map.addAnnotation(stackAnchor)
            } else {
                map.removeAnnotation(stackAnchor)
                stackView = nil
            }
            map.isPitchEnabled = stacked
            // Apple's own buildings would rise through the floors.
            map.showsBuildings = !stacked
            movedFrom = nil
            guard pendingFraming == nil, appliedFraming != 0 else { return }
            guard let camera = map.camera.copy() as? MKMapCamera else { return }
            camera.pitch = stacked ? CampusMapStack.pitch : 0
            let key = appliedFraming
            activeFraming = key
            announced = false
            map.setCamera(camera, animated: animatesCamera)
            DispatchQueue.main.async { [weak self, weak map] in
                guard let self, let map, activeFraming == key, !announced else { return }
                finishFraming(on: map)
            }
        }

        /// Projects the stack artwork and its native symbols for the current camera.
        func raise(_ map: MKMapView) {
            guard stacked, let scene = stackScene else { return }
            // Keep the screen-sized artwork in MapKit's annotation plane, even
            // when the camera pans beyond the building's geographic centre.
            let center = map.centerCoordinate
            if stackAnchor.coordinate.latitude != center.latitude || stackAnchor.coordinate.longitude != center.longitude {
                stackAnchor.coordinate = center
            }
            stackView?.show(scene, on: map)
            let floor = scene.levels.first { $0.plan != nil }
            let sight = StackSight(map: map, in: map)
            let visible = visible(in: map)
            draw(floor?.plan?.labels ?? [], on: map) { mark in
                guard let floor, let ground = sight?.ground(mark.point, height: floor.baseM),
                    visible.contains(map.convert(ground, toPointTo: map)) else { return nil }
                return ground
            }
        }

        // MARK: Camera and taps

        /// Every step of the camera, the person's and MapKit's own.
        func mapViewDidChangeVisibleRegion(_ map: MKMapView) {
            raise(map)
        }

        func mapView(_ map: MKMapView, regionWillChangeAnimated animated: Bool) {
            // MapKit need not report every step of a move it animates.
            if stacked { ticker.start() }
            if contact?.fingersDown == true {
                activeFraming = nil
            } else if activeFraming != nil {
                announced = true
            }
        }

        func mapView(_ map: MKMapView, regionDidChangeAnimated animated: Bool) {
            ticker.stop()
            raise(map)
            finishFraming(on: map, byUser: activeFraming == nil || contact?.fingersDown == true)
        }

        @objc func contactChanged(_ recognizer: MapContactRecognizer) {
            if recognizer.fingersDown {
                // Latch the interruption through deceleration after release.
                activeFraming = nil
                if recognizer.state == .began, let map = recognizer.view as? MKMapView {
                    movedFrom = map.centerCoordinate
                    startCamera = map.camera.copy() as? MKMapCamera
                }
            } else if let map = recognizer.view as? MKMapView {
                DispatchQueue.main.async { [weak self, weak map] in
                    guard let self, let map else { return }
                    applyFraming(to: map)
                }
            }
        }

        private func finishFraming(on map: MKMapView, byUser: Bool = false) {
            if activeFraming != nil, map.alpha == 0 { map.alpha = 1 }
            activeFraming = nil
            if byUser { report(map) }
            // Avoid starting another native move from inside its delegate.
            DispatchQueue.main.async { [weak self, weak map] in
                guard let self, let map else { return }
                applyFraming(to: map)
            }
        }

        /// Only flat browsing changes the focused building through the camera.
        private func report(_ map: MKMapView) {
            guard appliedFraming != 0, map.window != nil else { return }
            guard let from = movedFrom, let start = startCamera else { return }
            movedFrom = nil
            startCamera = nil
            let atStart = map.convert(from, toPointTo: map)
            let atEnd = map.convert(map.centerCoordinate, toPointTo: map)
            let moved = hypot(atStart.x - atEnd.x, atStart.y - atEnd.y)
            let end = map.camera
            let zoomed = abs(end.centerCoordinateDistance / start.centerCoordinateDistance - 1) >= 0.01
                && abs(end.pitch - start.pitch) < 1 && abs(end.heading - start.heading) < 1
            if stacked || (moved < 1 && !zoomed) { return }
            let visible = visible(in: map)
            let at = { (x: CGFloat, y: CGFloat) -> CampusMapPoint in
                let coordinate = map.convert(CGPoint(x: x, y: y), toCoordinateFrom: map)
                return CampusMapPoint(latitude: coordinate.latitude, longitude: coordinate.longitude)
            }
            let camera = CampusMapCamera(
                center: at(visible.midX, visible.midY),
                topLeft: at(visible.minX, visible.minY),
                topRight: at(visible.maxX, visible.minY),
                bottomRight: at(visible.maxX, visible.maxY),
                bottomLeft: at(visible.minX, visible.maxY))
            DispatchQueue.main.async { [onCamera] in onCamera(camera) }
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool { true }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            if gestureRecognizer is MapContactRecognizer { return true }
            var mark: FloorMark?
            var hit = touch.view
            while let view = hit, view !== gestureRecognizer.view {
                if let annotation = view as? MKAnnotationView {
                    guard let floorMark = annotation.annotation as? FloorMark else { return false }
                    mark = floorMark
                    break
                }
                if view is UIControl || view is MKCompassButton { return false }
                hit = view.superview
            }
            if (gestureRecognizer as? UITapGestureRecognizer)?.numberOfTapsRequired == 1 {
                tapRevision = drawnRevision
                touchedPlan = stacked && mark == nil ? stackView.flatMap { $0.hit(touch.location(in: $0)) } : nil
                touchedMark = mark
            }
            return true
        }

        /// Hands the position on once, as soon as MapKit has a fix.
        func deliverPosition(_ map: MKMapView) {
            guard locating, let position = map.userLocation.location,
                position.horizontalAccuracy >= 0, -position.timestamp.timeIntervalSinceNow < 60
            else { return }
            locating = false
            onLocated(CampusMapPoint(latitude: position.coordinate.latitude, longitude: position.coordinate.longitude))
        }

        func mapView(_ map: MKMapView, didUpdate userLocation: MKUserLocation) {
            deliverPosition(map)
        }

        @objc func doubleTapped(_ recognizer: UITapGestureRecognizer) { movedFrom = nil }

        @objc func tapped(_ recognizer: UITapGestureRecognizer) {
            guard tapRevision == drawnRevision, recognizer.state == .ended,
                let map = recognizer.view as? MKMapView else { return }
            if stacked {
                if let mark = touchedMark, let levelId {
                    guard marks[mark.id] === mark else { return }
                    switch mark.record.kind {
                    case let .room(id, _, _): onTap(.stackTap(levelId: levelId, hit: .label(unitId: id)))
                    case .amenity: onTap(.stackTap(levelId: levelId, hit: .amenity))
                    default: break
                    }
                } else if let touchedPlan { onTap(touchedPlan) }
                return
            }
            if let mark = touchedMark, mark.place == nil || marks[mark.id] !== mark { return }
            let location = recognizer.location(in: map)
            let coordinate = map.convert(location, toCoordinateFrom: map)
            // The map's scale here, over a few points across the tap.
            let span: CGFloat = 20
            let across = map.convert(CGPoint(x: location.x + span, y: location.y), toCoordinateFrom: map)
            let metres = MKMapPoint(coordinate).distance(to: MKMapPoint(across))
            onTap(.tap(point: CampusMapPoint(latitude: coordinate.latitude, longitude: coordinate.longitude),
                       levelId: levelId, metresPerPoint: metres / Double(span), mark: touchedMark?.place))
        }

        func mapView(_ map: MKMapView, didSelect view: MKAnnotationView) {
            map.deselectAnnotation(view.annotation, animated: false)
        }

        // MARK: Drawing

        /// Layer ids identify their content, so unchanged geometry stays in
        /// MapKit even when another part of the scene changes.
        func draw(_ layers: [CampusMapLayer], on map: MKMapView) {
            let wanted = Set(layers.map(\.id))
            let removed = overlays.filter { !wanted.contains($0.key) }
            if !removed.isEmpty { map.removeOverlays(Array(removed.values)) }
            removed.keys.forEach { overlays.removeValue(forKey: $0) }

            for (index, layer) in layers.enumerated() where overlays[layer.id] == nil {
                let overlay: MKOverlay
                switch layer.role {
                case .detailLine, .wallLine:
                    let lines = layer.lines.map { line -> MKPolyline in
                        let points = line.map(\.coordinate)
                        return MKPolyline(coordinates: points, count: points.count)
                    }
                    overlay = LineGroup(lines, role: layer.role, widthMeters: layer.widthM)
                default:
                    overlay = PolygonGroup(layer.polygons.map(\.shape), role: layer.role)
                }
                let level = Self.level(for: layer.role)
                let position = layers[..<index].filter { Self.level(for: $0.role) == level }.count
                map.insertOverlay(overlay, at: position, level: level)
                overlays[layer.id] = overlay
            }
        }

        func draw(_ records: [CampusMapMark], on map: MKMapView,
                  coordinateFor: (CampusMapMark) -> CLLocationCoordinate2D? = { $0.point.coordinate }) {
            var removed = marks
            var added: [FloorMark] = []
            for record in records {
                guard let coordinate = coordinateFor(record) else { continue }
                if let old = marks[record.id], old.record == record {
                    removed.removeValue(forKey: record.id)
                    if old.coordinate.latitude != coordinate.latitude || old.coordinate.longitude != coordinate.longitude {
                        old.coordinate = coordinate
                    }
                } else {
                    added.append(FloorMark(record, coordinate: coordinate))
                }
            }
            if !removed.isEmpty {
                map.removeAnnotations(Array(removed.values))
                for id in removed.keys { marks.removeValue(forKey: id) }
            }
            if !added.isEmpty {
                for mark in added { marks[mark.id] = mark }
                map.addAnnotations(added)
            }
        }

        /// Theme changes repaint existing native objects; they do not rebuild
        /// the scene or replace annotations while a text field is active.
        func prepareAppearance(_ value: String, on map: MKMapView) {
            guard value != appearance else { return }
            appearance = value
            icons = FloorMapIcons()
            for overlay in overlays.values {
                if let group = overlay as? PolygonGroup,
                    let renderer = map.renderer(for: group) as? MKMultiPolygonRenderer {
                    Self.style(renderer, role: group.role, traits: map.traitCollection)
                    renderer.setNeedsDisplay()
                } else if let group = overlay as? LineGroup,
                    let renderer = map.renderer(for: group) as? MetricLineRenderer {
                    renderer.color = Self.color(for: group.role, traits: map.traitCollection).cgColor
                    renderer.setNeedsDisplay()
                }
            }
            for mark in marks.values {
                (map.view(for: mark) as? FloorMarkView)?.show(mark, traits: map.traitCollection, icons: icons)
            }
            stackView?.invalidatePlanAppearance()
            stackView?.setNeedsDisplay()
        }

        func mapView(_ map: MKMapView, rendererFor overlay: MKOverlay) -> MKOverlayRenderer {
            if let group = overlay as? LineGroup {
                return MetricLineRenderer(
                    group: group, color: Self.color(for: group.role, traits: map.traitCollection))
            }
            if let group = overlay as? PolygonGroup {
                let renderer = MKMultiPolygonRenderer(multiPolygon: group)
                Self.style(renderer, role: group.role, traits: map.traitCollection)
                return renderer
            }
            return MKOverlayRenderer(overlay: overlay)
        }

        func mapView(_ map: MKMapView, viewFor annotation: MKAnnotation) -> MKAnnotationView? {
            if annotation === stackAnchor {
                let view = StackOverlayView(annotation: annotation, reuseIdentifier: nil)
                stackView = view
                if let scene = stackScene { view.show(scene, on: map) }
                return view
            }
            guard let mark = annotation as? FloorMark else { return nil }
            let view = map.dequeueReusableAnnotationView(withIdentifier: FloorMarkView.reuse, for: mark)
            if let view = view as? FloorMarkView {
                view.show(mark, traits: map.traitCollection, icons: icons)
                view.activate = { [weak self, weak mark] in
                    guard let self, let mark, self.marks[mark.id] === mark, let place = mark.place else { return false }
                    self.onSelect(place, self.levelId)
                    return true
                }
            }
            return view
        }

        private static func level(for role: CampusMapLayerRole) -> MKOverlayLevel {
            switch role {
            case .footprint, .focusedFootprint: .aboveRoads
            default: .aboveLabels
            }
        }

        private static func color(for role: CampusMapLayerRole, traits: UITraitCollection) -> UIColor {
            let color: Color = switch role {
            case .detailLine: Theme.muted
            case .wallLine: Theme.ink
            default: .clear
            }
            return UIColor(color).resolvedColor(with: traits)
        }

        private static func style(
            _ renderer: MKMultiPolygonRenderer,
            role: CampusMapLayerRole,
            traits: UITraitCollection
        ) {
            let color = { (role: Color) in UIColor(role).resolvedColor(with: traits) }
            renderer.fillColor = .clear
            renderer.strokeColor = .clear
            renderer.lineWidth = 0
            switch role {
            case .footprint:
                renderer.fillColor = color(Theme.surface2).withAlphaComponent(0.8)
                renderer.strokeColor = color(Theme.line)
                renderer.lineWidth = 1
            case .focusedFootprint:
                renderer.fillColor = color(Theme.surface)
                renderer.strokeColor = color(Theme.accent)
                renderer.lineWidth = 1.5
            case .levelOutline:
                renderer.fillColor = color(Theme.surface)
                renderer.strokeColor = color(Theme.line)
                renderer.lineWidth = 1
            case .classroom:
                renderer.fillColor = color(Theme.surface2)
            case .highlight:
                renderer.fillColor = color(Theme.accent).withAlphaComponent(0.35)
                renderer.strokeColor = color(Theme.accent)
                renderer.lineWidth = 2
            case .detailLine, .wallLine:
                break
            }
        }
    }
}

/// A passive, app-owned contact stream for pan, pinch and rotation alike.
/// It neither delays nor cancels touches and cannot block native recognizers.
final class MapContactRecognizer: UIGestureRecognizer {
    private var fingers: Set<UITouch> = []
    var fingersDown: Bool { !fingers.isEmpty }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        super.touchesBegan(touches, with: event)
        fingers.formUnion(touches)
        state = state == .possible ? .began : .changed
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
        super.touchesMoved(touches, with: event)
        state = .changed
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        super.touchesEnded(touches, with: event)
        fingers.subtract(touches)
        state = fingers.isEmpty ? .ended : .changed
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        super.touchesCancelled(touches, with: event)
        fingers.subtract(touches)
        state = fingers.isEmpty ? .cancelled : .changed
    }

    override func reset() {
        super.reset()
        fingers.removeAll()
    }

    override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
}

/// `setVisibleMapRect` needs a real size, which a new map does not have yet;
/// the compass follows the visible part on every layout.
final class MeasuredMapView: MKMapView {
    var laidOut: (() -> Void)?

    override func layoutSubviews() {
        super.layoutSubviews()
        laidOut?()
    }
}
