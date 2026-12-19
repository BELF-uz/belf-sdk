namespace Belf.Modules.EmployeeMonitoring.Services;

public sealed record EmployeeMonitoringActivityRecordedEvent(string Id, string Name, string EntityId, string IdempotencyKey);

public interface IEmployeeMonitoringActivityRecordedEventOutbox
{
    Task PublishAfterCommitAsync(EmployeeMonitoringActivityRecordedEvent moduleEvent, CancellationToken cancellationToken);
}

public sealed class EmployeeMonitoringActivityRecordedPublisher(IEmployeeMonitoringActivityRecordedEventOutbox outbox)
{
    public Task PublishAsync(string eventId, string entityId, CancellationToken cancellationToken = default) =>
        outbox.PublishAfterCommitAsync(
            new EmployeeMonitoringActivityRecordedEvent(eventId, "employee-monitoring.activity-recorded", entityId, eventId),
            cancellationToken);
}
