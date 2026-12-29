import XCTest
import Synchronization
@testable import Nova

@available(macOS 15.0, *)
final class WidgetPublisherTests: XCTestCase {
    @MainActor
    func testCoalescingCancellationAndRefresh() async {
        let stored = Mutex<CountsSnapshot?>(nil)
        let reloads = Mutex(0)
        let publisher = CountsPublisher(
            read: { stored.withLock { $0 } },
            save: { snapshot in stored.withLock { $0 = snapshot } },
            reload: { reloads.withLock { $0 += 1 } }
        )
        let counts = SessionCounts(working: 1, waiting: 0, offline: false)
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<8 {
                group.addTask { await publisher.publish(counts) }
            }
        }
        XCTAssertTrue(reloads.withLock { $0 } == 1)
        stored.withLock { $0 = CountsSnapshot(counts: counts, date: Date(timeIntervalSinceNow: -901)) }
        await publisher.publish(counts)
        XCTAssertTrue(reloads.withLock { $0 } == 2)
        await Task {
            withUnsafeCurrentTask { $0?.cancel() }
            await publisher.publish(nil)
        }.value
        XCTAssertTrue(stored.withLock { $0?.counts } == counts)
        await publisher.publish(nil)
        XCTAssertTrue(stored.withLock { $0 } == nil)
        XCTAssertTrue(reloads.withLock { $0 } == 3)
        let interrupted = CountsPublisher(
            read: {
                withUnsafeCurrentTask { $0?.cancel() }
                return nil
            },
            save: { _ in XCTFail("The publication was cancelled during the read") },
            reload: { XCTFail("No write took place") }
        )
        await Task { await interrupted.publish(counts) }.value
        let unavailable = CountsPublisher(
            read: { nil }, save: { _ in throw CocoaError(.fileWriteNoPermission) },
            reload: { XCTFail("A failed write cannot refresh the widget") }
        )
        await unavailable.publish(counts)
    }
}
