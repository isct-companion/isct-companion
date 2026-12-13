import Foundation
import IsctCore
import WebKit

/// `NativeWebCookies` over the store the school web views share. Core writes
/// an account's sign-in cookies and the web's site session into it before it
/// opens a school page for the person, reads the school cookies back for its
/// cookie manager (a page landed signed in, the app went to the background:
/// iOS ends background apps often, and WebKit keeps session cookies in
/// memory only), and clears every school website, both accounts', on
/// sign-out and reset.
///
/// Core runs the calls one at a time and drops stale writes; each call here
/// answers once WebKit has called back, however long that takes.
final class WebCookieSeed: NativeWebCookies, @unchecked Sendable {
    func write(cookies: [WebCookie]) async throws {
        // WebKit's own Set-Cookie parser for the URL each was received at:
        // a cookie built from properties loses the leading dot of `Domain`.
        let parsed = try cookies.flatMap { cookie in
            guard let url = URL(string: cookie.url) else { throw SdkError.InvalidInput(detail: "url") }
            let read = HTTPCookie.cookies(withResponseHeaderFields: ["Set-Cookie": cookie.setCookie], for: url)
            guard !read.isEmpty else { throw SdkError.InvalidInput(detail: "set-cookie") }
            return read
        }
        await onMain {
            let store = WKWebsiteDataStore.default().httpCookieStore
            for cookie in parsed {
                await store.setCookie(cookie)
            }
        }
    }

    /// Every school cookie of the store, session cookies included, with what
    /// WebKit keeps of it (the domain's leading dot included).
    func read() async throws -> [WebCookieRead] {
        await onMainValue {
            await WKWebsiteDataStore.default().httpCookieStore.allCookies()
                .filter { isSchoolDomain(domain: $0.domain) }
                .map { cookie in
                    let host = cookie.domain.hasPrefix(".") ? String(cookie.domain.dropFirst()) : cookie.domain
                    return WebCookieRead(
                        url: "https://\(host)\(cookie.path)",
                        name: cookie.name,
                        value: cookie.value,
                        domain: cookie.domain,
                        path: cookie.path,
                        secure: cookie.isSecure,
                        httpOnly: cookie.isHTTPOnly,
                        expires: cookie.expiresDate.map { Int64($0.timeIntervalSince1970) }
                    )
                }
        }
    }

    /// Removes every school cookie, then the rest of the school sites'
    /// website data (storage, caches). Core decides which domains are the
    /// school's (`isSchoolDomain`).
    func clear() async throws {
        await onMain {
            let data = WKWebsiteDataStore.default()
            let store = data.httpCookieStore
            for cookie in await store.allCookies() where isSchoolDomain(domain: cookie.domain) {
                await store.deleteCookie(cookie)
            }
            let types = WKWebsiteDataStore.allWebsiteDataTypes()
            let school = await data.dataRecords(ofTypes: types).filter { isSchoolDomain(domain: $0.displayName) }
            await data.removeData(ofTypes: types, for: school)
        }
    }

    /// Runs `work` on the main actor, where WebKit's store lives, and returns
    /// when it has.
    private func onMain(_ work: @escaping @MainActor () async -> Void) async {
        await Task { @MainActor in await work() }.value
    }

    /// Runs `work` on the main actor and returns what it gave.
    private func onMainValue<T: Sendable>(_ work: @escaping @MainActor () async -> T) async -> T {
        await Task { @MainActor in await work() }.value
    }
}
