import IsctCore
import MapKit
import SwiftUI
import UIKit
import simd

/// How the stack is seen and drawn, as on Android (`FloorMapView.kt`).
enum CampusMapStack {
    /// Degrees from straight down.
    static let pitch: CLLocationDegrees = 55
    /// How far the centre of the view must move, in the stack, for the
    /// person's move to count as going somewhere rather than a turn or tilt.
    static let panPoints: CGFloat = 48
    static let metresPerDegreeLatitude = 110_574.0
    static let metresPerDegreeLongitude = 111_320.0
}

/// Where a point at a height shows on screen, as MapKit's camera sees it.
/// MapKit projects only the ground, so a point at height `h` above ground
/// point `g` is projected through the ground point on the same line of
/// sight: seen from altitude `A` over ground point `c`, that is
/// `c + (g - c) · A / (A - h)`. Below the ground (`h` < 0) it falls short of
/// `g`, towards the camera, as it should. MapKit's camera gives its distance
/// from the centre of the view, its pitch and heading; Android works the
/// same out from MapLibre's field of view (`Sight`).
struct StackSight {
    private let map: MKMapView
    private let view: UIView
    private let target: CLLocationCoordinate2D
    private let eastMetres: Double
    private let altitude: Double
    private let cameraX: Double
    private let cameraY: Double

    init?(map: MKMapView, in view: UIView) {
        let camera = map.camera
        let distance = camera.centerCoordinateDistance
        guard distance > 0 else { return nil }
        let pitch = Double(camera.pitch) * Double.pi / 180
        let heading = camera.heading * .pi / 180
        self.map = map
        self.view = view
        target = camera.centerCoordinate
        altitude = distance * cos(pitch)
        // Behind the centre of the view, against the way the camera faces.
        let back = distance * sin(pitch)
        cameraX = -back * sin(heading)
        cameraY = -back * cos(heading)
        eastMetres = cos(target.latitude * .pi / 180) * CampusMapStack.metresPerDegreeLongitude
    }

    /// `nil` for a point at or above the camera, which no view shows.
    func at(_ point: CampusMapPoint, height: Double) -> CGPoint? {
        guard altitude > 0, height < altitude else { return nil }
        let x = (point.longitude - target.longitude) * eastMetres
        let y = (point.latitude - target.latitude) * CampusMapStack.metresPerDegreeLatitude
        let scale = altitude / (altitude - height)
        let groundX = cameraX + (x - cameraX) * scale
        let groundY = cameraY + (y - cameraY) * scale
        let ground = CLLocationCoordinate2D(
            latitude: target.latitude + groundY / CampusMapStack.metresPerDegreeLatitude,
            longitude: target.longitude + groundX / eastMetres)
        return map.convert(ground, toPointTo: view)
    }
}

/// A camera that shows a box at an angle. MapKit fits a box only from
/// straight above, so this works the angled camera out itself: a pinhole at
/// the given pitch and heading, with the focal length the map has now, is
/// moved and drawn back until the box's corners at each height all fall in
/// `room`.
enum StackFraming {
    struct Fit {
        let center: CLLocationCoordinate2D
        let distance: CLLocationDistance
    }

    static func fit(
        _ bounds: CampusMapBounds, heights: [Double], focal: Double, view: CGSize, room: CGRect,
        pitch: CLLocationDegrees, heading: CLLocationDirection
    ) -> Fit? {
        guard focal > 0, room.width > 1, room.height > 1 else { return nil }
        let latitude = (bounds.north + bounds.south) / 2
        let longitude = (bounds.east + bounds.west) / 2
        let east = cos(latitude * .pi / 180) * CampusMapStack.metresPerDegreeLongitude
        let north = CampusMapStack.metresPerDegreeLatitude
        let halfX = (bounds.east - bounds.west) / 2 * east
        let halfY = (bounds.north - bounds.south) / 2 * north
        let points = heights.flatMap { height in
            [(-halfX, -halfY), (halfX, -halfY), (halfX, halfY), (-halfX, halfY)].map {
                SIMD3<Double>($0.0, $0.1, height)
            }
        }
        let p = pitch * .pi / 180
        let t = heading * .pi / 180
        // The way the camera looks, its right and its up, in east-north-up.
        let forward = SIMD3<Double>(sin(p) * sin(t), sin(p) * cos(t), -cos(p))
        let right = SIMD3<Double>(cos(t), -sin(t), 0)
        let up = simd_cross(right, forward)
        let ahead = SIMD2<Double>(sin(t), cos(t))
        let across = SIMD2<Double>(cos(t), -sin(t))
        let middle = SIMD2<Double>(Double(view.width) / 2, Double(view.height) / 2)
        let goal = SIMD2<Double>(Double(room.midX), Double(room.midY))

        func project(_ centre: SIMD2<Double>, _ distance: Double) -> (low: SIMD2<Double>, high: SIMD2<Double>)? {
            let eye = SIMD3<Double>(centre.x, centre.y, 0) - distance * forward
            var low = SIMD2<Double>(repeating: .greatestFiniteMagnitude)
            var high = SIMD2<Double>(repeating: -.greatestFiniteMagnitude)
            for point in points {
                let seen = point - eye
                let depth = simd_dot(seen, forward)
                guard depth > 1 else { return nil }
                let screen = middle + focal / depth * SIMD2(simd_dot(seen, right), -simd_dot(seen, up))
                low = simd_min(low, screen)
                high = simd_max(high, screen)
            }
            return (low, high)
        }

        // The ground centre that puts the box's picture in the middle of
        // `room` at this distance, and that picture.
        func placed(_ distance: Double) -> (centre: SIMD2<Double>, low: SIMD2<Double>, high: SIMD2<Double>)? {
            var centre = SIMD2<Double>(0, 0)
            for _ in 0..<6 {
                guard let seen = project(centre, distance) else { return nil }
                let off = (seen.low + seen.high) / 2 - goal
                // A step right moves the picture left; a step ahead moves it
                // down, foreshortened by the pitch.
                centre += off.x * distance / focal * across
                centre -= off.y * distance / (focal * max(cos(p), 0.1)) * ahead
            }
            guard let seen = project(centre, distance) else { return nil }
            return (centre, seen.low, seen.high)
        }

        let roof = heights.max() ?? 0
        func fits(_ distance: Double) -> Bool {
            guard distance * cos(p) > roof + 1, let seen = placed(distance) else { return false }
            let size = seen.high - seen.low
            return size.x <= Double(room.width) && size.y <= Double(room.height)
        }

        var near = 1.0
        var far = 50_000.0
        guard fits(far) else { return nil }
        for _ in 0..<40 {
            let mid = (near + far) / 2
            if fits(mid) { far = mid } else { near = mid }
        }
        guard let seen = placed(far) else { return nil }
        return Fit(
            center: CLLocationCoordinate2D(
                latitude: latitude + seen.centre.y / north, longitude: longitude + seen.centre.x / east),
            distance: far)
    }
}
