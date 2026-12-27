#include "icontheme.hpp"
#include <algorithm>
#include <atomic>
#include <chrono>
#include <memory>
#include <utility>

#include <private/qguiapplication_p.h>
#include <private/qiconloader_p.h>
#include <qchar.h>
#include <qcontainerfwd.h>
#include <qcoreapplication.h>
#include <qcoreevent.h>
#include <qdatetime.h>
#include <qdeadlinetimer.h>
#include <qdir.h>
#include <qdiriterator.h>
#include <qdirlisting.h>
#include <qfileinfo.h>
#include <qhash.h>
#include <qicon.h>
#include <qiconengine.h>
#include <qlist.h>
#include <qlogging.h>
#include <qloggingcategory.h>
#include <qnamespace.h>
#include <qobject.h>
#include <qobjectdefs.h>
#include <qpa/qplatformtheme.h>
#include <qsettings.h>
#include <qstandardpaths.h>
#include <qstring.h>
#include <qstringbuilder.h>
#include <qstringlist.h>
#include <qstringview.h>
#include <qtenvironmentvariables.h>
#include <qthreadpool.h>
#include <qtimer.h>
#include <qtimezone.h>
#include <qtmetamacros.h>
#include <qtypes.h>

#include "desktopentry.hpp"
#include "logcat.hpp"

namespace {
QS_LOGGING_CATEGORY(logIconTheme, "quickshell.icontheme", QtWarningMsg);

constexpr qint64 APPLICATION_SCORE = 3000000000;
constexpr qint64 CATEGORY_SCORE = 1000000000;
constexpr qint64 CONTEXT_SCORE = 100000000;
constexpr qint64 CHAIN_SCORE = 1000000;
constexpr qint64 SVG_SCORE = 100000;
constexpr qint64 SCALABLE_SCORE = 50000;
// Sizes step by 2 so the plain svg tie-breaker stays below one size step.
constexpr qint64 SIZE_STEP = 2;
constexpr qint64 PLAIN_SVG_SCORE = 1;
// Covers the largest icons a shell draws at a scale of 2.
constexpr qint64 PREFERRED_RASTER_SIZE = 384;
// Lifts a png over the svgs of its theme and context: QtSvg ignores clipPath (QTBUG-118854).
constexpr qint64 PREFERRED_PNG_SCORE = 200000;
// Larger sizes tie. Keeps every size score below SCALABLE_SCORE.
constexpr qint64 LARGEST_RANKED_SIZE = 16384;
// Bounds size * scale.
constexpr qint64 LARGEST_SEGMENT_NUMBER = 65536;
// Folders that link to each other are reachable by a factorial number of paths.
constexpr int MAX_WALKS_PER_LINK_TARGET = 32;
constexpr auto RESCAN_DELAY = std::chrono::seconds(2);
// Application directories can change every few seconds without any icon changing.
constexpr auto UNCHANGED_RESCAN_DELAY = std::chrono::seconds(30);

struct ScanDirs {
	// Theme directories, the theme's own before its parents'.
	QStringList search;
	// Directories that hold icons outside of any theme.
	QStringList loose;
};

struct ScanResult {
	QHash<QString, QString> files;
	QHash<QString, qint64> scores;
};

// Read the way Qt does: a name can hold spaces, and only the [Icon Theme] section counts.
QStringList inheritedThemes(const QString& indexPath) {
	const auto index = QSettings(indexPath, QSettings::IniFormat);
	return index.value("Icon Theme/Inherits").toStringList();
}

bool isThemeName(const QString& name) {
	return !name.isEmpty() && name != "." && name != ".." && !name.contains('/');
}

// Where the themes, the ones they inherit and hicolor can be, whether or not they are there.
QStringList themeDirs(QStringList queue, const QStringList& baseDirs) {
	auto themes = QStringList();

	while (!queue.isEmpty() || !themes.contains("hicolor")) {
		const auto current = queue.isEmpty() ? QString("hicolor") : queue.takeFirst().trimmed();
		if (!isThemeName(current) || themes.contains(current)) continue;
		themes.append(current);

		for (const auto& base: baseDirs) {
			const auto indexPath = base + '/' + current + "/index.theme";
			if (!QFileInfo(indexPath).isFile()) continue;
			queue.append(inheritedThemes(indexPath));
			break;
		}
	}

	auto dirs = QStringList();
	for (const auto& name: std::as_const(themes)) {
		for (const auto& base: baseDirs) dirs.append(QDir::cleanPath(base + '/' + name));
	}

	return dirs;
}

ScanDirs scanDirs(const QString& theme) {
	const auto dataHome = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
	auto dataDirs = QStringList(dataHome);

	const auto systemDirs = qEnvironmentVariable("XDG_DATA_DIRS").trimmed();
	if (systemDirs.isEmpty()) dataDirs.append({"/usr/local/share", "/usr/share"});
	else dataDirs.append(systemDirs.split(QDir::listSeparator(), Qt::SkipEmptyParts));

	dataDirs.append(dataHome + "/flatpak/exports/share");
	dataDirs.append("/var/lib/flatpak/exports/share");

	auto baseDirs = QStringList({QDir::homePath() + "/.icons", dataHome + "/icons"});
	auto looseDirs = baseDirs;

	for (const auto& dir: std::as_const(dataDirs)) {
		baseDirs.append(dir + "/icons");
		looseDirs.append(dir + "/pixmaps");
	}

	baseDirs.removeDuplicates();
	looseDirs.removeDuplicates();

	auto search = themeDirs({theme}, baseDirs);
	search.removeIf([](const QString& dir) { return !QFileInfo(dir).isDir(); });
	return {.search = search, .loose = looseDirs};
}

qsizetype skipDigits(QStringView text, qsizetype from) {
	auto i = from;
	while (i < text.size() && text.at(i) >= u'0' && text.at(i) <= u'9') i++;
	return i;
}

struct SegmentSize {
	qint64 size = -1;
	qint64 scale = 1;
};

// Size and scale named by a path segment such as "48", "48x48@2" or "48x48@2x". No size is -1.
SegmentSize segmentSize(QStringView segment) {
	auto end = skipDigits(segment, 0);
	if (end == 0) return {};

	auto ok = false;
	const auto size = segment.first(end).toLongLong(&ok);
	if (!ok || size <= 0) return {};

	if (end < segment.size() && segment.at(end) == u'x') {
		const auto next = skipDigits(segment, end + 1);
		if (next == end + 1) return {};
		end = next;
	}

	auto scale = static_cast<qint64>(1);
	if (end < segment.size() && segment.at(end) == u'@') {
		const auto next = skipDigits(segment, end + 1);
		if (next == end + 1) return {};
		scale = segment.sliced(end + 1, next - end - 1).toLongLong(&ok);
		if (!ok || scale <= 0) return {};
		end = next < segment.size() && segment.at(next) == u'x' ? next + 1 : next;
	}

	if (end != segment.size()) return {};
	return {
	    .size = std::min(size, LARGEST_SEGMENT_NUMBER),
	    .scale = std::min(scale, LARGEST_SEGMENT_NUMBER),
	};
}

// Prefer the closest size at or above the preferred one, so icons scale down rather than up.
qint64 sizeScore(qint64 size) {
	if (size < PREFERRED_RASTER_SIZE) return size * SIZE_STEP;
	const auto above = std::min(size, LARGEST_RANKED_SIZE) - PREFERRED_RASTER_SIZE;
	return (LARGEST_RANKED_SIZE - above) * SIZE_STEP;
}

// The position of the scan directory that holds a directory, theme directories first.
qsizetype chainIndex(const QString& directory, const ScanDirs& dirs) {
	const auto holds = [&](const QString& dir) { return directory.startsWith(dir + '/'); };

	const auto search = std::ranges::find_if(dirs.search, holds);
	if (search != dirs.search.end()) return search - dirs.search.begin();

	const auto loose = std::ranges::find_if(dirs.loose, holds);
	if (loose != dirs.loose.end()) return dirs.search.size() + (loose - dirs.loose.begin());

	return dirs.search.size() + dirs.loose.size();
}

struct DirectoryScores {
	// Rasters count pixels, so a scaled directory counts its size times its scale.
	qint64 raster = 0;
	// A vector's size is the size it was designed for.
	qint64 vector = 0;
	bool preferredPng = false;
};

// Application icons win over other contexts, then earlier themes, then preferred pngs, then
// scalable and large sizes.
DirectoryScores directoryScores(const QString& directory, qsizetype rootEnd, const ScanDirs& dirs) {
	const auto count = dirs.search.size() + dirs.loose.size();
	auto score = std::clamp<qint64>(count - chainIndex(directory, dirs), 0, 99) * CHAIN_SCORE;

	static const auto contexts = QStringList({
	    "/places/",
	    "/devices/",
	    "/mimetypes/",
	    "/status/",
	    "/actions/",
	});

	const auto folder = QStringView(directory).sliced(rootEnd);
	const auto inFolder = [&](const QString& context) { return folder.contains(context); };
	if (folder.contains(u"/apps/")) score += APPLICATION_SCORE;
	else if (folder.contains(u"/categories/")) score += CATEGORY_SCORE;
	else if (std::ranges::any_of(contexts, inFolder)) score += CONTEXT_SCORE;

	if (folder.contains(u"/scalable/")) {
		return {.raster = score + SCALABLE_SCORE, .vector = score + SCALABLE_SCORE};
	}

	const auto segments = folder.split(u'/', Qt::SkipEmptyParts);
	for (const auto segment: segments) {
		const auto named = segmentSize(segment);
		if (named.size < 0) continue;

		const auto pixels = named.size * named.scale;
		return {
		    .raster = score + sizeScore(pixels),
		    .vector = score + sizeScore(named.size),
		    .preferredPng = pixels >= PREFERRED_RASTER_SIZE && !folder.contains(u"/symbolic/"),
		};
	}

	return {.raster = score, .vector = score};
}

bool isNameChar(QChar c) {
	const auto code = c.unicode();
	if (code >= u'a' && code <= u'z') return true;
	if (code >= u'A' && code <= u'Z') return true;
	if (code >= u'0' && code <= u'9') return true;
	return code == u'_' || code == u'.' || code == u'+' || code == u'-';
}

bool isSymbolicName(QStringView name) {
	return name.endsWith(u"-symbolic") || name.endsWith(u"-symbolic-rtl")
	    || name.endsWith(u"-symbolic-ltr") || name.endsWith(u".symbolic");
}

// The icon a file holds, or nothing.
QStringView iconName(QStringView file, const QStringList& suffixes) {
	const auto extension = file.lastIndexOf(u'.');
	if (extension <= 0 || !suffixes.contains(file.sliced(extension + 1))) return {};

	const auto name = file.first(extension);
	return std::ranges::all_of(name, isNameChar) ? name : QStringView();
}

qint64 fileScore(QStringView file, QStringView icon, const DirectoryScores& scores) {
	// Plain svg wins ties: some callers only read plain svg.
	if (file.endsWith(u".svg")) return scores.vector + SVG_SCORE + PLAIN_SVG_SCORE;
	if (file.endsWith(u".svgz")) return scores.vector + SVG_SCORE;
	if (scores.preferredPng && file.endsWith(u".png") && !isSymbolicName(icon))
		return scores.raster + PREFERRED_PNG_SCORE;
	return scores.raster;
}

// The icons and folders in a directory. The names share one string: a theme can have 90,000, and
// freeing that many small ones leaves holes the heap can't return.
struct Listing {
	struct Entry {
		qsizetype start = 0;
		qint32 size = 0;
		// Zero for a folder.
		qint32 iconSize = 0;
		bool linked = false;
	};

	QString names;
	QList<Entry> entries;

	void add(QStringView name, qsizetype iconSize, bool linked) {
		this->entries.append({
		    .start = this->names.size(),
		    .size = static_cast<qint32>(name.size()),
		    .iconSize = static_cast<qint32>(iconSize),
		    .linked = linked,
		});
		this->names.append(name);
	}

	[[nodiscard]] QStringView name(const Entry& entry) const {
		return QStringView(this->names).sliced(entry.start, entry.size);
	}
};

// Walks directories much like find -L does: links are followed, so a directory is scanned under
// the paths that reach it, up to a limit, and one that contains itself is skipped.
struct Scan {
	explicit Scan(const ScanDirs& dirs, const std::atomic_bool& cancelled)
	    : dirs(dirs)
	    , cancelled(cancelled) {}

	const ScanDirs& dirs;
	const std::atomic_bool& cancelled;
	ScanResult result;
	QStringList ancestors;
	QHash<QString, int> linkWalks;
	// By canonical path. Themes link whole folders, so many are walked more than once.
	QHash<QString, Listing> listings;
	qsizetype rootEnd = 0;

	void root(const QString& path, const QStringList& suffixes, bool recursive) {
		this->linkWalks.clear();
		this->listings.clear();
		this->rootEnd = path.size();
		this->directory(path, suffixes, recursive, false);
	}

	void directory(const QString& path, const QStringList& suffixes, bool recursive, bool linked) {
		if (this->cancelled) return;
		const auto canonical = QFileInfo(path).canonicalFilePath();
		if (canonical.isEmpty() || this->ancestors.contains(canonical)) return;
		if (linked && ++this->linkWalks[canonical] > MAX_WALKS_PER_LINK_TARGET) return;
		this->ancestors.append(canonical);

		const auto scores = directoryScores(path + '/', this->rootEnd, this->dirs);
		auto listing = this->listings.constFind(canonical);
		if (listing == this->listings.constEnd()) {
			listing = this->listings.insert(canonical, this->list(path, suffixes));
		}
		// A copy: the folders below add their own listings.
		const auto listed = *listing;

		for (const auto& entry: listed.entries) {
			if (this->cancelled) break;
			const auto name = listed.name(entry);
			if (entry.iconSize > 0 && !this->addFile(path, name, entry, scores)) continue;
			if (recursive) this->directory(path % u'/' % name, suffixes, recursive, entry.linked);
		}

		this->ancestors.removeLast();
	}

	// Most file systems tell the type along with the name, so only a link costs a stat. One named
	// like an icon is left to addFile(), which often needs none.
	Listing list(const QString& path, const QStringList& suffixes) {
		auto listing = Listing();

		for (const auto& entry: QDirListing(path, QDirListing::IteratorFlag::IncludeHidden)) {
			if (this->cancelled) break;
			const auto name = entry.fileName();
			const auto linked = entry.isSymLink();
			const auto iconSize = iconName(name, suffixes).size();

			if (iconSize > 0 && (linked || entry.isFile())) {
				listing.add(name, iconSize, linked);
			} else if (entry.isDir()) {
				listing.add(name, 0, linked);
			}
		}

		return listing;
	}

	// Keeps the file if it beats the ones seen for its icon. Returns true if it was a link to a folder.
	// One that wouldn't beat them is not looked at, so a folder behind it is skipped.
	bool addFile(
	    const QString& directory,
	    QStringView file,
	    const Listing::Entry& entry,
	    const DirectoryScores& scores
	) {
		const auto icon = file.first(entry.iconSize);
		const auto score = fileScore(file, icon, scores);
		const auto known = QString::fromRawData(icon.data(), icon.size());
		if (score <= this->result.scores.value(known, -1)) return false;

		const auto path = QString(directory % u'/' % file);

		if (entry.linked) {
			const auto target = QFileInfo(path);
			if (target.isDir()) return true;
			if (!target.exists()) return false;
		}

		const auto key = icon.toString();
		this->result.scores.insert(key, score);
		this->result.files.insert(key, path);
		return false;
	}
};

// The time of the last change, which no tool can set back, unlike the time of modification. The
// same value every time for a folder that does not exist.
qint64 changedTime(const QString& path) {
	return QFileInfo(path).metadataChangeTime(QTimeZone::UTC).toMSecsSinceEpoch();
}

// Qt's search paths come from the platform theme, and can name compiled in icons.
bool scansAll(const ScanDirs& dirs, const QStringList& paths) {
	return std::ranges::all_of(paths, [&](const QString& path) {
		return dirs.search.contains(path) || dirs.loose.contains(path) || !QFileInfo(path).isDir();
	});
}

// Applications may add icons to the user's hicolor without touching the theme's own folder, as
// package managers do.
QStringList userIconFolders() {
	auto folders = QStringList();

	const auto dataHome = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation);
	const auto userThemes = {QDir::homePath() + "/.icons/hicolor", dataHome + "/icons/hicolor"};
	for (const auto& theme: userThemes) {
		auto iter =
		    QDirIterator(theme, QDir::Dirs | QDir::NoDotAndDotDot, QDirIterator::Subdirectories);
		while (iter.hasNext()) folders.append(iter.next());
	}

	return folders;
}

// Whether Qt takes theme icons from the theme's folders and nowhere else. The platform theme may
// have its own icon engine, as KDE's does.
bool usesThemeFolders(const QString& icon) {
	static const auto isLoader = [&] {
		const auto* platform = QGuiApplicationPrivate::platformTheme();
		if (!platform) return false;
		const auto engine = std::unique_ptr<QIconEngine>(platform->createIconEngine(icon));
		return engine && engine->key() == "QIconLoaderEngine";
	}();

	// A theme that is an icon font or an engine plugin has no valid XDG theme of its name.
	return isLoader && QIconLoader::instance()->theme().isValid();
}
} // namespace

IconThemeScanner::IconThemeScanner(IconThemeIndex* index, QString theme)
    : index(index)
    , theme(std::move(theme))
    , themePaths(QIcon::themeSearchPaths())
    , loosePaths(QIcon::fallbackSearchPaths())
    , fallbackTheme(index->fallbackTheme) {
	this->setAutoDelete(true);
}

void IconThemeScanner::run() {
	const auto dirs = scanDirs(this->theme);

	// Before the scan, so a change during it is noticed.
	auto folders = IconThemeIndex::FolderTimes();
	auto paths = themeDirs({this->theme, this->fallbackTheme}, this->themePaths);
	for (const auto& path: this->loosePaths) paths.append(QDir::cleanPath(path));

	if (scansAll(dirs, paths)) {
		for (const auto& path: paths + userIconFolders()) folders.emplaceBack(path, changedTime(path));
	}

	auto scan = Scan(dirs, this->index->scanCancelled);

	for (const auto& dir: dirs.search) scan.root(dir, {"svg", "svgz", "png"}, true);
	for (const auto& dir: dirs.loose) scan.root(dir, {"svg", "svgz", "png", "xpm"}, false);

	QMetaObject::invokeMethod(
	    this->index,
	    [index = this->index,
	     theme = this->theme,
	     files = std::move(scan.result.files),
	     folders = std::move(folders)]() mutable {
		    index->onScanCompleted(theme, std::move(files), std::move(folders));
	    },
	    Qt::QueuedConnection
	);
}

IconThemeIndex::IconThemeIndex() {
	this->rescanTimer.setSingleShot(true);
	QObject::connect(&this->rescanTimer, &QTimer::timeout, this, &IconThemeIndex::scan);

	// The index is never destroyed, so the application cannot be left with a dead filter.
	this->announcedTheme = QIcon::themeName();
	if (auto* app = QCoreApplication::instance()) app->installEventFilter(this);
}

IconThemeIndex* IconThemeIndex::instance() {
	static auto* instance = new IconThemeIndex(); // NOLINT
	return instance;
}

void IconThemeIndex::setTheme(const QString& theme) {
	// A system change still waiting for its announcement was already readable.
	const auto previous = QIcon::themeName();
	QIcon::setThemeName(theme);
	const auto current = QIcon::themeName();

	if (current != previous || current != this->announcedTheme) this->announce(current);

	// A handler may have set another theme.
	this->index(QIcon::themeName());
}

// An application filter sees every object's events. Nothing is announced here: a themeChanged
// handler may delete the window Qt is still delivering to. Qt 6.8 sends ThemeChange to windows
// only, and its palette event before the name updates. qt6ct, and Qt 6.8 without a window,
// send neither, so a shown window checks too.
bool IconThemeIndex::eventFilter(QObject* watched, QEvent* event) {
	const auto type = event->type();

	if (type == QEvent::ApplicationPaletteChange) {
		this->queueFollow();
	} else if (type == QEvent::ThemeChange || (type == QEvent::Show && watched->isWindowType())) {
		if (QIcon::themeName() != this->announcedTheme) this->queueFollow();
	}

	return this->QObject::eventFilter(watched, event);
}

void IconThemeIndex::queueFollow() {
	if (this->followQueued) return;
	this->followQueued = true;

	const auto follow = [this] {
		this->followQueued = false;
		this->followTheme();
	};
	QMetaObject::invokeMethod(this, follow, Qt::QueuedConnection);
}

// A name the program set hides the system's, so a system change does nothing while one is set.
void IconThemeIndex::followTheme() {
	const auto current = QIcon::themeName();
	if (current != this->announcedTheme) this->announce(current);
}

void IconThemeIndex::announce(const QString& current) {
	qCDebug(logIconTheme) << "Icon theme changed from" << this->announcedTheme << "to" << current;
	this->announcedTheme = current;
	this->mThemeRevision++;

	// Before the signals: a handler that spins the event loop must not see an older scan published.
	if (this->started) this->index(current);

	emit this->themeChanged();
	emit this->themeRevisionChanged();
}

QString IconThemeIndex::file(const QString& icon) {
	if (!this->started) this->index(QIcon::themeName());
	return this->files.value(icon);
}

void IconThemeIndex::index(const QString& theme) {
	if (this->started && theme == this->indexedTheme) return;
	this->indexedTheme = theme;
	this->scanCancelled = true;
	this->rescanTimer.stop();
	this->unchangedUntil = QDeadlineTimer();

	if (!this->started) {
		this->started = true;

		QObject::connect(
		    DesktopEntryManager::instance(),
		    &DesktopEntryManager::aboutToUpdate,
		    this,
		    &IconThemeIndex::onApplicationsChanged
		);
	}

	this->scan();
}

// Installing an application usually installs its icons. The first index is still scanning
// when the desktop entries first load.
void IconThemeIndex::onApplicationsChanged() {
	if (this->mRevision == 0) return;
	const auto unchanged =
	    std::chrono::ceil<std::chrono::milliseconds>(this->unchangedUntil.remainingTimeAsDuration());
	this->rescanTimer.start(std::max<std::chrono::milliseconds>(RESCAN_DELAY, unchanged));
}

void IconThemeIndex::scan() {
	if (this->scanInProgress) {
		this->scanQueued = true;
		return;
	}

	qCDebug(logIconTheme) << "Scanning icon theme" << this->indexedTheme;
	this->scanInProgress = true;
	this->scanQueued = false;
	this->scanCancelled = false;
	this->fallbackTheme = QIcon::fallbackThemeName();
	auto* scanner = new IconThemeScanner(this, this->indexedTheme);
	QThreadPool::globalInstance()->start(scanner);
}

void IconThemeIndex::onScanCompleted(
    const QString& theme,
    QHash<QString, QString> files,
    FolderTimes folders
) {
	this->scanInProgress = false;

	// A cancelled scan is partial, even if its theme was set again since. It left scanQueued set.
	const auto current = !this->scanCancelled && theme == this->indexedTheme;
	const auto changed = this->mRevision == 0 || files != this->files;
	if (current && !changed) this->unchangedUntil = QDeadlineTimer(UNCHANGED_RESCAN_DELAY);

	if (current) {
		this->folders = std::move(folders);
		this->checkedCurrent = false;
	}

	if (current && changed) {
		qCDebug(logIconTheme) << "Indexed" << files.size() << "icons of" << theme;
		this->files = std::move(files);
		this->mRevision++;
		emit this->revisionChanged();
	}

	if (this->scanQueued) this->scan();
}

bool IconThemeIndex::rulesOut(const QString& icon) {
	if (this->mRevision == 0 || this->scanInProgress || this->rescanTimer.isActive()) return false;
	if (this->folders.isEmpty() || this->indexedTheme != QIcon::themeName()) return false;
	// The index leaves out names with other characters, and Qt reads a name with a slash as a path.
	if (icon.isEmpty() || !std::ranges::all_of(icon, isNameChar)) return false;

	// Qt draws "a-b-c" with the icon of "a-b" or "a" if it has to.
	auto name = icon;
	while (!name.isEmpty()) {
		if (this->files.contains(name)) return false;
		name.truncate(std::max<qsizetype>(name.lastIndexOf('-'), 0));
	}

	if (!usesThemeFolders(icon)) return false;
	if (this->isCurrent()) return true;

	this->onApplicationsChanged();
	return false;
}

// Checked once per pass of the event loop: a list of icons is looked up in one go.
bool IconThemeIndex::isCurrent() {
	if (this->checkedCurrent) return true;
	if (this->fallbackTheme != QIcon::fallbackThemeName()) return false;

	const auto unchanged = [](const auto& folder) {
		return changedTime(folder.first) == folder.second;
	};
	if (!std::ranges::all_of(this->folders, unchanged)) return false;

	this->checkedCurrent = true;
	QMetaObject::invokeMethod(this, [this] { this->checkedCurrent = false; }, Qt::QueuedConnection);
	return true;
}
