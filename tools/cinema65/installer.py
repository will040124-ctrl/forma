"""Build the per-user x64 MSI from the verified portable zip, never a profile.

Use --public after package-sources.ps1 -Version 1.0.3 -PublicRelease.
Only the Windows SDK runtime and makecab (included in Windows) are used.
"""
import argparse
import ctypes as ct
from contextlib import contextmanager
from pathlib import Path, PurePosixPath
import hashlib
import subprocess
import tempfile
import uuid
import zipfile

ROOT = Path(__file__).resolve().parents[2]
VERSION = "1.0.3"
FILE_VERSION = VERSION + ".0"
PREVIOUS = ("1.0.0", "1.0.1", "1.0.2")
NAME = "Forma HiFi"
FOLDER = "FORMAHFI|" + NAME
MSI = ct.windll.msi


def checked(operation, *args):
    code = getattr(MSI, operation)(*args)
    if code:
        raise OSError(code, operation)


@contextmanager
def handle(operation, *args):
    h = ct.c_uint()
    checked(operation, *args, ct.byref(h))
    try:
        yield h
    finally:
        MSI.MsiCloseHandle(h)


def guid(value):
    return "{" + str(uuid.uuid5(uuid.NAMESPACE_URL, "forma-hifi/stable/windows-x64/" + value)).upper() + "}"


# Preserve the stable per-user family, component keys and directory names.
# Only the product code changes for the major upgrade.
UPGRADE_CODE = guid("upgrade")
# Public installers have distinct product codes. Match exactly one
# known product, never a semicolon-separated list or an unknown related MSI.
PREVIOUS_PRODUCTS = [guid("product/" + v) for v in (*PREVIOUS, "1.0.1/public", "1.0.2/public")]
MATCH_PREVIOUS = "(" + " OR ".join(f'FORMA_PREV = "{code}"' for code in PREVIOUS_PRODUCTS) + ")"
DISCOVERY = [
    ("FindRelatedProducts", "NOT Installed", 25),
    ("LaunchConditions", "", 100),
]


def digest(file):
    with file.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def import_data(db, temp, name, fields, keys, data):
    columns = [field.split(":") for field in fields.split()]
    lines = [*zip(*columns), (name, *keys.split()), *data]
    if any(len(row) != len(columns) for row in data):
        raise ValueError(f"Malformed {name} data")
    rows = ["\t".join("" if v is None else str(v) for v in row) for row in lines]
    file = temp / (name + ".idt")
    file.write_bytes(("\r\n".join(rows) + "\r\n").encode("gbk"))
    try:
        checked("MsiDatabaseImportW", db, str(temp), file.name)
    except OSError as error:
        raise RuntimeError(f"Could not author {name}") from error


def stream(db, table, name, path):
    sql = f"INSERT INTO `{table}` (`Name`, `Data`) VALUES (?, ?)"
    with handle("MsiDatabaseOpenViewW", db, sql) as view:
        rec = MSI.MsiCreateRecord(2)
        try:
            checked("MsiRecordSetStringW", rec, 1, name)
            checked("MsiRecordSetStreamW", rec, 2, str(path))
            checked("MsiViewExecute", view, rec)
        finally:
            MSI.MsiCloseHandle(rec)
            MSI.MsiViewClose(view)


DIRS = {
    "": ("APPDIR", "UserApps", FOLDER),
    "licenses": ("Licenses", "APPDIR", "licenses"),
    "monet": ("Monet", "APPDIR", "monet"),
    "试听曲库": ("Samples", "APPDIR", "SAMPLES|试听曲库"),
    "主题对照试听": ("Ink", "APPDIR", "INK|主题对照试听"),
    "主题制作": ("Themes", "APPDIR", "THEMES|主题制作"),
    "试听曲库/版本试听": ("Pairs", "Samples", "PAIRS|版本试听"),
}


def cabinet(temp, archive, folders, public):
    # File identifiers are ASCII and have a fixed order in the cabinet.
    files = []
    entries = []
    seen = set()
    with zipfile.ZipFile(archive) as z:
        for i, item in enumerate(sorted(z.infolist(), key=lambda p: p.filename), 1):
            path = PurePosixPath(item.filename)
            parent = "" if path.parent == PurePosixPath(".") else str(path.parent)
            if (parent not in folders or item.filename != str(path) or "\\" in path.name
                    or ":" in path.name or not path.name or not item.file_size or item.filename.lower() in seen):
                raise ValueError(item.filename)
            seen.add(item.filename.lower())
            folder = folders[parent][0]
            title = path.name
            player = title == "forma-hifi.exe"
            alias = "FormaPlayer" if player else f"Item{i:04}"
            ext = path.suffix[1:4].upper()
            short = f"F{i:07}" + ("." + ext if ext else "")
            (temp / alias).write_bytes(z.read(item))
            files.append((alias, "Files_" + folder, short + "|" + title,
                          item.file_size, FILE_VERSION if player else "", "", 16896, i))
            entries.append(f"{alias} {alias}")
    required = {
        "forma-hifi.exe", "使用说明.txt",
        "licenses/libopus-copying.txt", "licenses/symphonia-adapter-libopus-mit.txt",
        "licenses/rustybuzz-mit.txt", "licenses/tiny-skia-bsd.txt",
        "licenses/unicode-segmentation-mit.txt", "主题制作/starter.json", "theme.schema.json",
        "guide.en.txt", "guide.de.txt", "guide.ja.txt", "notice.txt",
        "主题制作/forma-scenes.md", "主题制作/atrium.json", "主题制作/forma-scene.schema.json",
        "主题制作/tide.json", "forma-map-0.9.6.md", "forma-management-0.9.7.md", "forma-languages.md",
    }
    if public:
        required.update(f"monet/{name}.png" for name in ("meadow", "wind", "path", "flower", "parasol", "woman"))
        if sum(name.startswith("licenses/") for name in seen) != 22:
            raise ValueError("Incomplete public license set")
    else:
        required.update({
            "试听曲库/preview-rain.cmd", "试听曲库/preview-doom.cmd",
            "主题对照试听/lines.ttml", "主题对照试听/lines.flac",
            "主题对照试听/preview-wall.cmd", "主题对照试听/preview-glass.cmd",
        })
    if len(files) != (47 if public else 87) or not required <= seen:
        raise ValueError(f"Expected the verified {VERSION} package")
    ddf = [
        ".OPTION EXPLICIT", ".Set CabinetNameTemplate=Forma.cab", ".Set DiskDirectory1=.",
        ".Set MaxDiskSize=0", ".Set MaxCabinetSize=0", ".Set FolderSizeThreshold=0",
        ".Set Cabinet=ON", ".Set Compress=ON", ".Set CompressionType=MSZIP",
        ".Set UniqueFiles=ON", *entries,
    ]
    (temp / "files.ddf").write_bytes(("\r\n".join(ddf) + "\r\n").encode("ascii"))
    result = subprocess.run(["makecab.exe", "/F", "files.ddf"], cwd=temp, capture_output=True)
    if result.returncode or not (temp / "Forma.cab").is_file():
        raise RuntimeError((result.stdout + result.stderr).decode("gbk", "replace")[-900:])
    return files


def dialogs(table):
    table("TextStyle", "TextStyle:s72 FaceName:s32 Size:i2 Color:I4 StyleBits:I2",
          "TextStyle", [
              ("Normal", "Microsoft YaHei UI", 9, 0x383125, 0),
              ("Title", "Microsoft YaHei UI", 17, 0x473A18, 1),
              ("Theme", "Microsoft YaHei UI", 10, 0x554913, 1),
          ])
    windows, controls, events = [], [], []

    def view(name, title, info, note, label, action, cancel=False, remove=False):
        windows.append((name, 50, 50, 364, 204, 3, NAME, "Action", "Action", "Cancel" if cancel else "Action"))
        def put(key, kind, x, y, width, height, text, following="", flags=3):
            controls.append((name, key, kind, x, y, width, height, flags, "", text, following, ""))
        put("Brand", "Text", 20, 15, 325, 13, "{\\Theme}FORMA     /     HiFi             " + VERSION + "    ·    Windows x64")
        put("Intro", "Text", 20, 40, 325, 34, "{\\Title}" + title)
        put("Body", "Text", 20, 80, 324, 44, info)
        put("Notice", "Text", 20, 127, 324, 25, note)
        put("Separator", "Line", 0, 156, 364, 1, "")
        put("Action", "PushButton", 182 if cancel else 270, 171, 75, 19, label, "Cancel" if cancel else "Action")
        if remove:
            events.append((name, "Action", "[REMOVE]", "ALL", "1", 1))
        events.append((name, "Action", "EndDialog", action, "1", 2))
        if cancel:
            put("Cancel", "PushButton", 270, 171, 75, 19, "取消 / Cancel", "Action")
            events.append((name, "Cancel", "EndDialog", "Exit", "1", 1))

    view("Welcome", "安装 / Install Forma HiFi",
         "为当前用户安装并添加开始菜单快捷方式。  Install for this user and add a Start menu shortcut.",
         "请先退出 Forma HiFi。  Close Forma before installing.", "安装 / Install", "Return", True)
    view("Update", "升级 / Update Forma HiFi",
         f"升级到 {VERSION}，保留曲库和设置。  Update to {VERSION} for this user and keep your library and settings.",
         "请先退出 Forma HiFi。  Close Forma before updating.", "升级 / Update", "Return", True)
    view("Maintain", "卸载 / Remove Forma HiFi",
         "仅移除本版程序和随附文件。  Remove this edition and its bundled files.",
         "保留个人曲库与设置。  Your music and settings stay in place.", "卸载 / Remove", "Return", True, True)
    view("Complete", "已完成 / Done",
         "安装后可从开始菜单打开 " + NAME + "。  After installation, launch Forma from the Start menu.",
         "按 Ctrl+K 搜索语言。  Press Ctrl+K and search for English.", "完成 / Finish", "Return")
    view("Failed", "未能完成 / Setup failed",
         "请检查磁盘空间和写入权限。  Close Forma and check free space and folder permissions.",
         "也可使用免安装版。  The portable edition is also available.", "关闭 / Close", "Return")
    table("Dialog", "Dialog:s72 HCentering:i2 VCentering:i2 Width:i2 Height:i2 Attributes:I4 Title:L128 Control_First:s50 Control_Default:S50 Control_Cancel:S50", "Dialog", windows)
    table("Control", "Dialog_:s72 Control:s50 Type:s20 X:i2 Y:i2 Width:i2 Height:i2 Attributes:I4 Property:S50 Text:L0 Control_Next:S50 Help:L50", "Dialog_ Control", controls)
    table("ControlEvent", "Dialog_:s72 Control_:s50 Event:s50 Argument:l255 Condition:S255 Ordering:I2", "Dialog_ Control_ Event Argument Condition", events)
    table("InstallUISequence", "Action:s72 Condition:S255 Sequence:I2", "Action", [
        *DISCOVERY,
        ("CostInitialize", "", 800), ("FileCost", "", 900), ("CostFinalize", "", 1000),
        ("Welcome", "NOT Installed AND NOT REMOVE AND NOT FORMA_PREV", 1100),
        ("Update", "NOT Installed AND NOT REMOVE AND FORMA_PREV", 1105),
        ("Maintain", "Installed AND NOT REMOVE AND NOT REINSTALL", 1110),
        ("ExecuteAction", "", 1300), ("Complete", "", -1), ("Failed", "", -3),
    ])


def assemble(temp, archive, output, public):
    folders = {k: v for k, v in DIRS.items() if not public or k in ("", "licenses", "monet", "主题制作")}
    files = cabinet(temp, archive, folders, public)
    package = guid(digest(archive))
    product = guid("product/" + VERSION + ("/public" if public else ""))
    with handle("MsiOpenDatabaseW", str(output), ct.c_void_p(3)) as db:
        # Chinese long filenames in MSI tables must not depend on the user's
        # regional settings. Readers validate every extracted name afterwards.
        codepage = temp / "encoding.idt"
        codepage.write_bytes(b"\r\n\r\n936\t_ForceCodepage\r\n")
        checked("MsiDatabaseImportW", db, str(temp), codepage.name)
        with handle("MsiGetSummaryInformationW", db, None, 20) as summary:
            for index, value in {1:936, 2:"Installation Database", 3:NAME, 4:"Forma",
                                 7:"x64;2052", 9:package, 14:500, 15:10,
                                 18:"Forma HiFi packaging", 19:2}.items():
                number = isinstance(value, int)
                checked("MsiSummaryInfoSetPropertyW", summary, index, (2 if index==1 else 3) if number else 30,
                        value if number else 0, None, None if number else value)
            checked("MsiSummaryInfoPersist", summary)

        def table(name, fields, keys, data):
            import_data(db, temp, name, fields, keys, data)

        table("Property","Property:s72 Value:l0","Property",[
            ("ProductCode",product), ("UpgradeCode",UPGRADE_CODE),
            ("ProductLanguage",2052), ("ProductName",NAME), ("ProductVersion",VERSION),
            ("Manufacturer","Forma"), ("ARPNOMODIFY","1"), ("ARPPRODUCTICON","Forma.exe"),
            ("DefaultUIFont","Normal"), ("INSTALLLEVEL",1),
            ("SecureCustomProperties","FORMA_PREV;FORMA_SAME_OR_NEWER"),
        ])
        # Both version bounds are inclusive. The condition below checks product codes.
        # A blank Remove field means REMOVE=ALL. Never ignore a removal failure.
        table("Upgrade",
              "UpgradeCode:s38 VersionMin:S20 VersionMax:S20 Language:S255 Attributes:i4 Remove:S255 ActionProperty:s72",
              "UpgradeCode VersionMin VersionMax Language Attributes", [
            (UPGRADE_CODE, PREVIOUS[0], PREVIOUS[-1], "2052", 0x100 | 0x200, None, "FORMA_PREV"),
            (UPGRADE_CODE, VERSION, None, None, 0x100 | 0x002, None, "FORMA_SAME_OR_NEWER"),
        ])
        # FindRelatedProducts returns a list. Reject foreign or multiple product
        # codes rather than sharing APPDIR or uninstalling an unexpected package.
        table("LaunchCondition", "Condition:s255 Description:l255", "Condition", [
            ("Installed OR NOT ALLUSERS",
             "仅支持为当前用户安装。  Install Forma HiFi for the current user only."),
            ("Installed OR NOT FORMA_SAME_OR_NEWER",
             "已安装相同或更新的正式版。  The same or a newer stable release is already installed."),
            (f"Installed OR NOT FORMA_PREV OR ({MATCH_PREVIOUS} AND NOT REMOVE AND NOT REINSTALL)",
             "无法安全升级现有安装。  Setup cannot safely update the existing installation."),
        ])
        table("Directory","Directory:s72 Directory_Parent:S72 DefaultDir:l255","Directory",[
            ("TARGETDIR","","SourceDir"), ("LocalAppDataFolder","TARGETDIR","."),
            ("UserApps","LocalAppDataFolder","Programs"), ("ProgramMenuFolder","TARGETDIR","."),
            *folders.values(),
        ])
        table("Feature","Feature:s38 Feature_Parent:S38 Title:L64 Description:L255 Display:I2 Level:i2 Directory_:S72 Attributes:i2","Feature",[
            ("Player","",NAME,"播放器和主题制作资料" if public else "播放器、主题制作资料及试听曲库",1,1,"APPDIR",0),
        ])
        identifiers = [v[0] for v in folders.values()]
        table("Registry","Registry:s72 Root:i2 Key:l255 Name:L255 Value:L0 Component_:s72","Registry",[
            ("Key_"+k, 1, r"Software\Forma\HiFi\Installer\Stable",k,"["+k+"]","Files_"+k)
            for k in identifiers
        ])
        table("Component","Component:s72 ComponentId:S38 Directory_:s72 Attributes:i2 Condition:S255 KeyPath:S72","Component",[
            ("Files_"+k, guid(k), k, 260, "", "Key_"+k) for k in identifiers
        ])
        table("FeatureComponents","Feature_:s38 Component_:s72","Feature_ Component_",[
            ("Player","Files_"+k) for k in identifiers
        ])
        table("RemoveFile","FileKey:s72 Component_:s72 FileName:L255 DirProperty:s72 InstallMode:i2","FileKey",[
            ("Cleanup_"+k,"Files_"+k,"",k,2) for k in identifiers
        ])
        table("File","File:s72 Component_:s72 FileName:l255 FileSize:i4 Version:S72 Language:S20 Attributes:I2 Sequence:i2","File",files)
        table("Media","DiskId:i2 LastSequence:i2 DiskPrompt:L64 Cabinet:S255 VolumeLabel:S32 Source:S72","DiskId",[
            (1,len(files),"","#Forma.cab","",""),
        ])
        table("Icon","Name:s72 Data:v0","Name",[])
        stream(db,"Icon","Forma.exe",ROOT / "apps" / "forma-hifi" / "resources" / "forma-hifi.ico")
        stream(db,"_Streams","Forma.cab",temp / "Forma.cab")
        table("Shortcut","Shortcut:s72 Directory_:s72 Name:l128 Component_:s72 Target:s72 Arguments:S255 Description:L255 Hotkey:I2 Icon_:S72 IconIndex:I2 ShowCmd:I2 WkDir:S72","Shortcut",[
            ("Menu","ProgramMenuFolder",FOLDER,"Files_APPDIR","[#FormaPlayer]","",NAME,"","Forma.exe",0,1,"APPDIR")
        ])
        steps = "Action:s72 Condition:S255 Sequence:I2"
        table("InstallExecuteSequence",steps,"Action",[
            *DISCOVERY,
            ("CostInitialize","",800), ("FileCost","",900), ("CostFinalize","",1000),
            ("InstallValidate","",1400), ("InstallInitialize","",1500),
            # Inside the transaction, before scripting any new files, registry
            # values or shortcuts in the same locations as the previous release.
            ("RemoveExistingProducts",f"NOT Installed AND NOT REMOVE AND NOT REINSTALL AND {MATCH_PREVIOUS}",1501),
            ("ProcessComponents","",1600),
            ("UnpublishFeatures","",1800), ("RemoveRegistryValues","",2600),
            ("RemoveShortcuts","",3200), ("RemoveFiles","",3500), ("RemoveFolders","",3600),
            ("InstallFiles","",4000), ("CreateShortcuts","",4500), ("WriteRegistryValues","",5000),
            ("RegisterUser","",6000), ("RegisterProduct","",6100), ("PublishFeatures","",6300),
            ("PublishProduct","",6400), ("InstallFinalize","",6600)
        ])
        table("AdminExecuteSequence",steps,"Action",[
            ("CostInitialize","",800), ("FileCost","",900), ("CostFinalize","",1000),
            ("InstallValidate","",1400), ("InstallInitialize","",1500), ("InstallAdminPackage","",3900),
            ("InstallFiles","",4000), ("InstallFinalize","",6600),
        ])
        dialogs(table)
        checked("MsiDatabaseCommit",db)


def verify(temp, output, archive):
    # /a creates a private administrative image. No product registration,
    # registry writes, start menu shortcuts or running player on the host.
    destination = temp / "extracted"
    destination.mkdir()
    result = subprocess.run(["msiexec.exe", "/a", str(output), "/qn", "/norestart",
                             "TARGETDIR=" + str(destination), "/L*v", str(temp / "extract.log")],
                            creationflags=subprocess.CREATE_NO_WINDOW, timeout=120)
    if result.returncode:
        data = (temp / "extract.log").read_bytes()
        log = data.decode("utf-16" if data.startswith(b"\xff\xfe") else "mbcs", "replace")
        errors = [s for s in log.splitlines() if "Error" in s or "错误" in s]
        raise RuntimeError((result.returncode, errors[-6:]))
    [app] = destination.rglob("forma-hifi.exe")
    files = {p.relative_to(app.parent).as_posix() for p in app.parent.rglob("*") if p.is_file()}
    with zipfile.ZipFile(archive) as z:
        if files != set(z.namelist()):
            raise AssertionError(sorted(files.symmetric_difference(set(z.namelist()))))
        for key in files:
            if digest(app.parent / key) != hashlib.sha256(z.read(key)).hexdigest():
                raise AssertionError(key)
    print(f"MSI extraction verified against all {len(files)} files in the zip.")


def build(public=False):
    release = ROOT / "artifacts" / (f"forma-hifi-{VERSION}" + ("-public" if public else ""))
    base = release / f"forma-hifi-v{VERSION}-windows-x64"
    if release.resolve() != release:
        raise ValueError("Unexpected release directory")
    archive = Path(str(base) + ".zip")
    check = Path(str(archive) + ".sha256").read_text(encoding="utf-8").split()[0]
    if digest(archive) != check:
        raise ValueError("Portable package checksum mismatch")
    staging = ROOT / "target" / "installer"
    staging.mkdir(exist_ok=True, parents=True)
    if staging.resolve().parent != ROOT / "target":
        raise ValueError(staging)
    target = Path(str(base) + ".msi")
    signature = Path(str(target) + ".sha256")
    if target.exists() or signature.exists():
        raise FileExistsError(target)
    with tempfile.TemporaryDirectory(prefix="forma-msi-", dir=staging) as work:
        temp = Path(work).resolve()
        if temp.parent != staging or not temp.name.startswith("forma-msi-"):
            raise ValueError(temp)
        output = temp / target.name
        assemble(temp, archive, output, public)
        verify(temp, output, archive)
        checksum = digest(output)
        output.rename(target)
        signature.write_text(checksum+"  "+target.name+"\n", encoding="ascii")
        print(checksum, target)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public", action="store_true", help="Install the release without preview media.")
    build(parser.parse_args().public)
