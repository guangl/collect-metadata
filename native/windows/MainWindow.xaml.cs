using System.ComponentModel;
using System.Diagnostics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;

namespace CollectMetadata;

public sealed partial class MainWindow : Window
{
    private sealed class Entry(string title, string group, string[] paths, ServerWork? work) : INotifyPropertyChanged
    {
        public string Title { get; } = title;
        public string Group { get; } = group;
        public string[] Paths { get; } = paths;
        public ServerWork? Work { get; } = work;
        public Candidate[] Choices { get; set; } = [];
        public string? Exported { get; set; }
        public string Caption => (Work == null ? $"{Paths.Length} 个文件" : Group) + " · " + status;
        private string status = "待处理";
        public event PropertyChangedEventHandler? PropertyChanged;
        public void SetStatus(string value)
        {
            status = value;
            PropertyChanged?.Invoke(this, new(nameof(Caption)));
        }
    }

    private List<Entry> local = [], remote = [], visible = [];
    private string output = "", connected = "";
    private bool busy, started;
    private bool Local => (Navigation.SelectedItem as NavigationViewItem)?.Tag as string == "local";
    public MainWindow()
    {
        InitializeComponent();
        started = true;
        Navigation.SelectedItem = Navigation.MenuItems[0];
    }

    private async Task Run(Func<Task> action)
    {
        if (busy) return;
        busy = true;
        Navigation.IsEnabled = false;
        Notice.Text = "";
        try { await action(); }
        catch (Exception e) { Notice.Text = e.Message; }
        finally { busy = false; Navigation.IsEnabled = true; UpdateActions(); }
    }

    private async Task<string?> DirectoryPicker()
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
        picker.FileTypeFilter.Add("*");
        return (await picker.PickSingleFolderAsync())?.Path;
    }

    private void ChangeSource(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (!started) return;
        Heading.Text = Local ? "本地文件夹" : "Emby 媒体库";
        LocalTools.Visibility = Batch.Visibility = Local ? Visibility.Visible : Visibility.Collapsed;
        ServerTools.Visibility = Local ? Visibility.Collapsed : Visibility.Visible;
        Search.Text = ""; Notice.Text = "";
        Refresh();
    }

    private async void Scan(object sender, RoutedEventArgs args) => await Run(async () =>
    {
        var path = await DirectoryPicker();
        if (path == null) return;
        var preview = await Engine.Call<Preview>(new { action = "scan", folder = path });
        local = preview.works.Select(w => new Entry(w.query, "", w.source_files, null)).ToList();
        FolderName.Text = path; Search.Text = "";
        Notice.Text = $"已识别 {local.Count} 部作品 · {preview.files} 个文件 · 跳过 {preview.skipped} 项";
        Refresh();
    });
    private async void PickOutput(object sender, RoutedEventArgs args) => await Run(async () =>
    {
        var path = await DirectoryPicker();
        if (path != null) Output.Text = output = path;
    });
    private async void Connect(object sender, RoutedEventArgs args) => await Run(async () =>
    {
        var address = Server.Text.Trim();
        var libraries = await Engine.Call<Library[]>(new { action = "catalog", server = address });
        remote = libraries.SelectMany(lib => lib.works.Select(w => new Entry(w.title, lib.name, [], w))).ToList();
        connected = address; Search.Text = "";
        Libraries.ItemsSource = new[] { "全部媒体库" }.Concat(libraries.Select(x => x.name)).ToList();
        Libraries.SelectedIndex = 0;
        Notice.Text = $"已读取 {libraries.Length} 个媒体库";
        Refresh();
    });

    private void FilterLibrary(object sender, SelectionChangedEventArgs args) { if (started) Refresh(); }
    private void FilterWorks(object sender, TextChangedEventArgs args) { if (started) Refresh(); }
    private void ServerChanged(object sender, TextChangedEventArgs args) { if (started) UpdateActions(); }
    private void SelectWork(object sender, SelectionChangedEventArgs args)
    {
        if (!started) return;
        var choices = (Works.SelectedItem as Entry)?.Choices ?? [];
        Candidates.ItemsSource = choices;
        Candidates.SelectedIndex = -1;
        Candidates.Visibility = choices.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        UpdateActions();
    }
    private void SelectCandidate(object sender, SelectionChangedEventArgs args) { if (started) UpdateActions(); }
    private void Refresh()
    {
        visible = (Local ? local : remote).Where(w => w.Title.Contains(Search.Text, StringComparison.OrdinalIgnoreCase)
            && (Local || Libraries.SelectedIndex < 1 || w.Group == Libraries.SelectedItem as string)).ToList();
        Works.ItemsSource = visible;
        UpdateActions();
    }
    private void UpdateActions()
    {
        var row = Works.SelectedItem as Entry;
        Submit.Content = Local ? "刮削所选作品" : "提交所选作品到服务器";
        Submit.IsEnabled = row != null && (Local ? output.Length > 0 && (row.Choices.Length == 0 || Candidates.SelectedItem != null) : Server.Text.Trim() == connected);
        Batch.IsEnabled = output.Length > 0 && visible.Count > 0;
        Reveal.Visibility = row?.Exported == null ? Visibility.Collapsed : Visibility.Visible;
    }
    private async Task Collect(Entry item, Candidate? candidate)
    {
        item.SetStatus("刮削中");
        try {
            var result = await Engine.Call<Outcome>(new { action = "collect", paths = item.Paths, directory = output, candidate });
            item.Choices = result.candidates ?? [];
            item.Exported = result.output?.directory;
            string stage = result.stage switch { "success" => "已采集", "partial" => "部分完成", "not_found" => "未匹配", "choice" => "待选择", "failed" => "失败", _ => result.stage };
            item.SetStatus(string.Join(" · ", new[] { stage, result.output?.message ?? result.message }.Where(x => !string.IsNullOrEmpty(x))));
        } catch (Exception e) { item.SetStatus(e.Message); }
        if (Works.SelectedItem == item) {
            Candidates.ItemsSource = item.Choices;
            Candidates.SelectedIndex = -1;
            Candidates.Visibility = item.Choices.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        }
    }
    private async void CollectAll(object sender, RoutedEventArgs args) => await Run(async () =>
    {
        foreach (var row in visible) await Collect(row, null);
    });
    private async void CollectOne(object sender, RoutedEventArgs args) => await Run(async () =>
    {
        if (Works.SelectedItem is not Entry row) return;
        if (Local) await Collect(row, Candidates.SelectedItem as Candidate);
        else if (row.Work is ServerWork work) {
            var id = await Engine.Call<long>(new { action = "enqueue", server = connected, id = work.id, scope = work.kind });
            row.SetStatus($"已提交 #{id}");
        }
    });
    private void OpenResult(object sender, RoutedEventArgs args)
    {
        if (Works.SelectedItem is Entry { Exported: string path } && Directory.Exists(path))
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
    }
}
