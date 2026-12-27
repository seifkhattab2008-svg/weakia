// Settings search index: "page:label" -> { label, page, group, keywords }.
// Phase 4 builds the search box on top of this.
(() => {
  const index = window.searchIndex = {};
  const add = (page, group, keywords, labels) => labels.split('|').forEach(label => {
    index[`${page}:${label}`] = { label, page, group, keywords };
  });
  add('overlay', 'Overlay', 'hud statistics position طبقة', 'GPU|Horizontal position|Vertical position|Background opacity|Custom font color|Accent color|Monitor|Lock position|Font|Weight|Crisp text|Scale|Update interval (ms)|Show CPU name|Mute microphone');
  add('overlay', 'Overlay', 'hud overlay look طبقة شكل', 'Colour values by limits|Show an icon before each value|Hide the recording indicator|Darker background (instead of blur)|Maximum width (px, 0 = no limit)|Suggest a style for the game|Hide the overlay when the game closes|Panel monitor|Filter buttons in the bar');
  add('items', 'Items', 'metrics units labels العناصر', 'Show units|Show labels|Total power (CPU + GPU)|Session energy|CPU power limit|Charger wattage|Top program by memory|Disk read|Disk write|Drive power-on hours|Download speed|Upload speed|Resolution|Refresh rate|HDR|1% low|0.1% low|FPS of the last minute|Bottleneck|GPU latency|Device temperature (summary)|GPU fan|Temperature and FPS correlation|CPU throttling|GPU throttling|Top program by CPU|Uptime|Logged crashes');
  add('performance', 'Metrics', 'speed network crash throttle المؤشرات', 'Run speed test|FPS per minute|Top programs by memory|Top programs by CPU|Throttling log|Crash log|Fan speed against GPU temperature');
  add('styles', 'Styles', 'theme look الأنماط', 'CPU name|Use default metrics');
  add('recording', 'Recording', 'video capture audio تسجيل', 'Folder|Resolution|Custom width|Custom height|FPS|Bitrate (Mbps)|Codec|Quality|System audio|Microphone|Filename|Hide overlay|Record on iGPU|Source|Window|Capture monitor|Region left|Region top|Region width|Region height|Stop after|Max file size|Keep free disk space|Hide cursor|Watermark|Watermark text|Auto bitrate|Separate microphone track|Keep a replay buffer|Replay length|Replay disk limit|Save replay hotkey|Encode on|Graphics card|Camera|Camera size|Camera position|Round camera|Record with controller|Macro buttons|Container');
  add('screenshots', 'Screenshots', 'shot image لقطة', 'Folder|Format|Filename|Delay (seconds)|Capture monitor|Source|Window|Region left|Region top|Region width|Region height|Include cursor|JPEG quality|Show countdown|Capture with controller|Burn in metrics|Smart name|FPS|CPU usage|CPU temperature|GPU usage|GPU temperature|RAM');
  add('filters', 'Filters', 'color display ألوان', 'Preset|Brightness|Contrast|Saturation|Gamma|Hue|Warmth|Show original');
  add('general', 'General', 'startup tray language عام', 'Language|Start with Windows|Start minimised|Always run as administrator|Close to tray|Desktop widget');
  add('general', 'Panel', 'window theme kiosk controller لوحة', 'Simple mode|Developer mode|Panel theme|Panel accent color|Mini panel|Open the panel with the game|Controller navigation|Kiosk mode|Reset all');
  add('general', 'Notifications', 'tray toast إشعارات', 'Notify when recording starts|Notify when recording stops|Notify on alerts|Notify when an export finishes|Notify over fullscreen games');
  add('general', 'Maintenance', 'update log safe uninstall theme صيانة تحديث سجل', 'Check for updates|Show run log|Show when a setting was changed|Safe mode after a failed start');
  add('system', 'Diagnostics', 'check stutter dns فحص تقطيع', 'Run full diagnostic|Check stutter and game load|Flush DNS cache');
  add('system', 'Startup', 'boot بدء التشغيل', 'Show startup entries');
  add('system', 'Processes', 'task manager priority العمليات', 'Refresh list');
  add('system', 'HWiNFO (external)', 'sensors حساسات', 'Read HWiNFO sensors');
  add('filters', 'Filters', 'color blind monitor game عمى الألوان', 'Colour-blind mode|Switch A/B|Filter monitor|Games');
  add('performance', 'Session', 'game timer fps الجلسة', 'Detect games automatically|Show the overlay with the game|Rolling window (seconds)|Keep 1% and 0.1% lows|Sessions to keep');
  add('performance', 'Game profiles', 'per game بروفايل', 'Save current overlay for this game');
  add('performance', 'Alerts', 'warning temperature ping تنبيه', 'CPU temperature alert|CPU temperature limit (°C)|GPU temperature alert|GPU temperature limit (°C)|Disk temperature alert|Disk temperature limit (°C)|Low FPS alert|FPS floor|Seconds below floor|High ping alert (pings 1.1.1.1)|Ping limit (ms)|Cooldown (seconds)');
})();
