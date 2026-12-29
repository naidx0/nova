import XCTest
@testable import Nova

final class InboxHeaderTests: XCTestCase {
    func testMailAndNewsShowTheSendingServiceAndTimeInSeconds() throws {
        let state = try JSONDecoder().decode(InboxState.self, from: Data(#"""
        {"count":[0,0,0,0],"rows":[
            {"at":"a","who":"Dock office","what":"Departure","then":1700000000000,
             "service":{"key":"mail","name":"Mail"}},
            {"at":"b","who":"MAP-42","what":"Labels","then":1700000005000,
             "service":{"key":"linear","name":"Linear"}},
            {"at":"c","what":"Read","card":{"from":"Dock office","title":"Read",
             "then":1700000009000,"why":[],"speaks":[],"busy":false,"buttons":[],"came":""}},
            {"at":"d","notice":{"who":"Studio","what":"Ready","more":"","place":"",
             "sign":"asks","runs":false,"answers":[],"then":1700000012000}},
            {"at":"e","kind":"News","count":2},
            {"at":"f","then":0}
        ]}
        """#.utf8))
        XCTAssertEqual(state.rows.compactMap { $0.service?.key }, ["mail", "linear"])
        XCTAssertEqual(state.rows.compactMap { $0.service?.name }, ["Mail", "Linear"])
        XCTAssertEqual(state.rows.compactMap { $0.arrived?.timeIntervalSince1970 },
                       [1_700_000_000, 1_700_000_005, 1_700_000_009, 1_700_000_012])
    }
}
