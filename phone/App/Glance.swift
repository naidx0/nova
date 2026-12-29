import ActivityKit
import SwiftUI
import WidgetKit

extension View {
    func novaGlance(_ desk: PhoneDesk) -> some View {
        modifier(Glance(desk: desk))
    }
}

private struct Glance: ViewModifier {
    @Environment(\.scenePhase) private var phase
    let desk: PhoneDesk

    private var counts: SessionCounts? {
        guard desk.paired else { return nil }
        return SessionCounts(working: desk.workingCount, waiting: desk.waitingCount,
                             offline: desk.saved || desk.computers.isEmpty ||
                                desk.computers.contains { $0.reach != "Here" })
    }

    func body(content: Content) -> some View {
        content.task(id: phase == .active ? counts : nil) {
            guard phase == .active else { return }
            let current = counts
            // A fresh frame can race the first empty projection at startup.
            if current == nil || current?.busy == false {
                try? await Task.sleep(for: .milliseconds(500))
            }
            while !Task.isCancelled {
                await publish(current)
                guard current?.busy == true, current?.offline == false else { break }
                // Renew only while visible. Suspended apps cannot guarantee live updates.
                try? await Task.sleep(for: .seconds(90))
            }
        }
    }

    private func publish(_ current: SessionCounts?) async {
        let previous = CountsSnapshot.read()
        let now = Date()
        if previous?.counts != current || previous.map({ now.timeIntervalSince($0.date) > 900 }) == true {
            do {
                try CountsSnapshot.save(current.map { CountsSnapshot(counts: $0, date: now) })
                WidgetCenter.shared.reloadTimelines(ofKind: SessionCounts.widgetKind)
            } catch {
                // An unavailable app group must not block updates to an existing activity.
            }
        }

        let activities = Activity<NovaActivity>.activities
        guard let current, current.busy else {
            for activity in activities {
                await activity.end(nil, dismissalPolicy: .immediate)
            }
            return
        }
        let content = ActivityContent(state: current, staleDate: now.addingTimeInterval(180))
        if let existing = activities.first {
            await existing.update(content)
        } else if !Task.isCancelled && ActivityAuthorizationInfo().areActivitiesEnabled {
            _ = try? Activity<NovaActivity>.request(attributes: NovaActivity(), content: content, pushType: nil)
        }
    }
}
