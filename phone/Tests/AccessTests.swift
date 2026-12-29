import XCTest
@testable import Nova

final class AccessTests: XCTestCase {
    func testWidgetOpensOnlyTheListAndNeverAnswers() throws {
        XCTAssertTrue(GlanceDestination.matches(try XCTUnwrap(URL(string: "nova://sessions/"))))
        for value in ["nova://sessions/?allow=true", "nova://sessions/#answer", "nova://sessions/open", "nova://join/", "https://sessions/"] {
            XCTAssertFalse(GlanceDestination.matches(try XCTUnwrap(URL(string: value))))
        }
    }

    private let first = String(repeating: "bc", count: 32)
    private let last = String(repeating: "a1", count: 16)

    func testOpeningCameraIsSeparateFromScanning() {
        XCTAssertEqual(PairingScreen(scan: true, hasLink: false), .opening)
        XCTAssertEqual(PairingScreen(scan: true, hasLink: true), .manual)
        XCTAssertEqual(PairingScreen(scan: false, hasLink: false), .manual)
        XCTAssertEqual(PairingScreen.camera(granted: true, available: true), .scanning)
    }

    func testDeniedCameraGoesStraightToPaste() {
        XCTAssertEqual(PairingScreen.camera(granted: false, available: false), .manual)
        XCTAssertEqual(PairingScreen.camera(granted: false, available: true), .manual)
    }

    func testBusyCameraCanBeRetriedOrBypassed() {
        var screen = PairingScreen.camera(granted: true, available: false)
        XCTAssertEqual(screen, .failed)
        screen.retry()
        XCTAssertEqual(screen, .opening)
        screen = .manual
        screen.retry()
        XCTAssertEqual(screen, .manual)
    }

    func testForeignCodeStopsScanningWithoutAnInvitation() {
        var screen = PairingScreen.scanning
        XCTAssertNil(screen.receive("https://phone.example/other"))
        XCTAssertEqual(screen, .failed)
        XCTAssertNil(screen.receive("nova://join/#" + first + "." + last))
        screen.retry()
        XCTAssertEqual(screen, .opening)
        screen = .scanning
        XCTAssertNotNil(screen.receive("nova://join/#" + first + "." + last))
    }

    func testBadPasteStaysOnLinkPage() {
        var screen = PairingScreen.manual
        XCTAssertNil(screen.receive("not an invitation"))
        XCTAssertEqual(screen, .manual)
    }

    func testScanAndLinkAgreeAndDoNotContactTheWebPage() throws {
        let fragment = "#" + first + "." + last
        let direct = "nova://join/" + fragment
        XCTAssertEqual(Invitation(direct)?.link, direct)
        XCTAssertEqual(Invitation("https://phone.example/open/" + fragment)?.link, direct)
        XCTAssertEqual(Invitation(" \n" + direct + "  ")?.link, direct)
        XCTAssertEqual(Invitation("https://phone.example/" + fragment.uppercased())?.link, direct)
    }

    #if DEBUG || (NOVA_WALK && targetEnvironment(simulator))
    func testSimulatorUsesDesktopQRWithoutDigits() throws {
        let link = "nova://join/#" + first + "." + last
        let payload = try XCTUnwrap(Invitation(link)?.fixtureQR)
        XCTAssertTrue(payload.hasPrefix("https://"))
        XCTAssertEqual(Invitation(payload)?.link, link)
        XCTAssertNil(Invitation(payload + "123456"))
        #if targetEnvironment(simulator)
        let decoded = try FixtureScanner.readPicture(payload)
        XCTAssertEqual(Invitation(decoded)?.link, link)
        #endif
    }
    #endif

    func testOnlyACompleteDeviceInvitationCanBeUsed() {
        let fragment = "#" + first + "." + last
        for prefix in ["", "nova://other/", "nova://join/more", "http://phone.example/",
                       "nova://join/?digits=1", "https://user@phone.example/", "file:///tmp/"] {
            XCTAssertNil(Invitation(prefix + fragment))
        }
        for value in ["", fragment + "0", String(fragment.dropLast()),
                      fragment.replacingOccurrences(of: ".", with: "x"), fragment + "#",
                      fragment.replacingOccurrences(of: "b", with: "g")] {
            XCTAssertNil(Invitation("nova://join/" + value))
        }
    }

    func testCodeIsExactlySixASCIIDigitsAndNeverPartOfTheLink() {
        let digits = String(repeating: "0", count: 6)
        XCTAssertTrue(Invitation.accepts(digits))
        for text in [digits + "1", "123", "abc123", "１２３４５６", digits + "\n"] {
            XCTAssertFalse(Invitation.accepts(text))
        }
        XCTAssertNil(Invitation("nova://join/#" + first + "." + last + digits))
    }
}
