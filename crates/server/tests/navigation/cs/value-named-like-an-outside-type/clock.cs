using System;
using System.Net.Http;
using NodaTime;

class Clock {
    bool Stopped(TimeSpan t) => t == TimeSpan.Zero;
    double Seconds(TimeSpan t) => t.TotalSeconds;
    double Hour() => new TimeSpan(1, 0, 0).TotalHours;
    HttpClient Client(TimeSpan t) => new HttpClient { Timeout = t };
    string Name() => nameof(HttpClient.BaseAddress);
    void Cancel(HttpClient HttpClient) => HttpClient.CancelPendingRequests();
    bool Ended(Duration d) => d == Duration.Zero;
}
