var repoOwner = "borrageiros";
var repoName = "CloudShot";
var apiUrl = "https://api.github.com/repos/" + repoOwner + "/" + repoName + "/releases/latest";
var readmeUrl = "https://raw.githubusercontent.com/" + repoOwner + "/" + repoName + "/main/README.md";
var readmeSourceUrl = "https://github.com/" + repoOwner + "/" + repoName + "/blob/main/README.md";

// Release assets are named CloudShot-<version>-<os>-<arch><kind>
// (scripts/dist.sh, scripts/dist.ps1).
var assetPattern = /^CloudShot-[^-]+-(windows|linux|macos)-(x64|x86|arm64)(-setup\.exe|-portable\.zip|-portable\.tar\.gz|\.deb|\.AppImage|\.dmg)$/;

var osOrder = ["windows", "macos", "linux"];
var osNames = { windows: "Windows", macos: "macOS", linux: "Linux" };

var kindNames = {
  "-setup.exe": "Installer (.exe)",
  "-portable.zip": "Portable (.zip)",
  "-portable.tar.gz": "Portable (.tar.gz)",
  ".deb": "Debian / Ubuntu (.deb)",
  ".AppImage": "AppImage",
  ".dmg": "Disk image (.dmg)"
};

// The installer first, then the portable build.
var kindOrder = ["-setup.exe", ".dmg", ".deb", ".AppImage", "-portable.zip", "-portable.tar.gz"];

function archName(os, arch) {
  if (os === "macos") {
    return arch === "arm64" ? "Apple Silicon" : "Intel";
  }
  return arch === "x86" ? "32-bit" : "64-bit";
}

function parseAsset(asset) {
  var match = assetPattern.exec(asset.name || "");
  if (!match || !asset.browser_download_url) {
    return null;
  }
  return { os: match[1], arch: match[2], kind: match[3], url: asset.browser_download_url };
}

// The visitor's system, or null (phones, unknown).
function detectOs() {
  var ua = navigator.userAgent || "";
  if (/Android|iPhone|iPad|iPod/.test(ua)) {
    return null;
  }
  if (/Windows/.test(ua)) {
    return "windows";
  }
  if (/Macintosh|Mac OS X/.test(ua)) {
    return "macos";
  }
  if (/Linux|X11|CrOS/.test(ua)) {
    return "linux";
  }
  return null;
}

// The download offered on the main button for a system. Browsers do not
// tell Apple Silicon from Intel, so macOS gets Apple Silicon (the Intel
// build is listed below).
var primaryChoice = {
  windows: { arch: "x64", kind: "-setup.exe" },
  macos: { arch: "arm64", kind: ".dmg" },
  linux: { arch: "x64", kind: ".AppImage" }
};

function findAsset(parsed, os, arch, kind) {
  for (var i = 0; i < parsed.length; i++) {
    var p = parsed[i];
    if (p.os === os && p.arch === arch && p.kind === kind) {
      return p;
    }
  }
  return null;
}

function link(href, text) {
  var a = document.createElement("a");
  a.className = "download-link";
  a.href = href;
  a.textContent = text;
  a.rel = "noopener noreferrer";
  return a;
}

// One list per system: a row per architecture with its files.
function renderGroups(container, parsed, firstOs) {
  var order = osOrder.slice();
  if (firstOs) {
    order.splice(order.indexOf(firstOs), 1);
    order.unshift(firstOs);
  }
  for (var o = 0; o < order.length; o++) {
    var os = order[o];
    var archs = [];
    for (var i = 0; i < parsed.length; i++) {
      if (parsed[i].os === os && archs.indexOf(parsed[i].arch) === -1) {
        archs.push(parsed[i].arch);
      }
    }
    if (archs.length === 0) {
      continue;
    }
    archs.sort(function (a, b) {
      // 64-bit / Apple Silicon first.
      var rank = { arm64: 0, x64: 1, x86: 2 };
      return rank[a] - rank[b];
    });
    var title = document.createElement("h3");
    title.textContent = osNames[os];
    container.appendChild(title);
    var list = document.createElement("ul");
    list.className = "download-list";
    for (var j = 0; j < archs.length; j++) {
      var item = document.createElement("li");
      var label = document.createElement("span");
      label.textContent = archName(os, archs[j]) + ":";
      item.appendChild(label);
      var first = true;
      for (var k = 0; k < kindOrder.length; k++) {
        var asset = findAsset(parsed, os, archs[j], kindOrder[k]);
        if (!asset) {
          continue;
        }
        if (!first) {
          item.appendChild(document.createTextNode(" \u00b7 "));
        }
        var text = kindNames[asset.kind];
        if (os === "macos" && asset.kind === "-portable.zip") {
          text = "App (.zip)";
        }
        item.appendChild(link(asset.url, text));
        first = false;
      }
      list.appendChild(item);
    }
    container.appendChild(list);
  }
}

// Releases whose files use other names: list every file as it is.
function renderPlainList(container, assets) {
  var list = document.createElement("ul");
  list.className = "download-list";
  for (var i = 0; i < assets.length; i++) {
    if (!assets[i].browser_download_url) {
      continue;
    }
    var item = document.createElement("li");
    item.appendChild(link(assets[i].browser_download_url, assets[i].name));
    list.appendChild(item);
  }
  container.appendChild(list);
}

function isHeading(line) {
  return /^#{1,6}\s/.test(line);
}

function isDownloadHeading(line) {
  return isHeading(line) && /download/i.test(line);
}

function stripReadmeForPage(markdown) {
  var lines = markdown.replace(/\r\n/g, "\n").split("\n");
  var output = [];
  var skipDownloadSection = false;
  var skippedTitle = false;

  for (var i = 0; i < lines.length; i++) {
    var line = lines[i];

    if (!skippedTitle && /^#\s/.test(line)) {
      skippedTitle = true;
      continue;
    }

    if (isDownloadHeading(line)) {
      skipDownloadSection = true;
      continue;
    }

    if (skipDownloadSection) {
      if (isHeading(line)) {
        skipDownloadSection = false;
        output.push(line);
      }
      continue;
    }

    output.push(line);
  }

  return output.join("\n").trim();
}

function enhanceReadmeLinks(container) {
  var links = container.querySelectorAll("a[href^='http']");
  for (var i = 0; i < links.length; i++) {
    links[i].target = "_blank";
    links[i].rel = "noopener noreferrer";
  }
}

function initReadme() {
  var container = document.getElementById("readme-content");
  if (!container) {
    return;
  }

  fetch(readmeUrl)
    .then(function (response) {
      if (!response.ok) {
        throw new Error("Failed to fetch README");
      }
      return response.text();
    })
    .then(function (markdown) {
      var trimmed = stripReadmeForPage(markdown);
      container.innerHTML = marked.parse(trimmed);
      container.classList.remove("loading");
      enhanceReadmeLinks(container);
    })
    .catch(function () {
      container.classList.remove("loading");
      container.innerHTML =
        '<p class="note">Could not load README automatically. ' +
        '<a href="' + readmeSourceUrl + '" target="_blank" rel="noopener noreferrer">View on GitHub</a>.</p>';
    });
}

function initDownloads() {
  var latestVersionLabel = document.getElementById("latest-version-label");
  var latestButton = document.getElementById("btn-latest");
  var groups = document.getElementById("download-groups");
  var note = document.getElementById("download-note");

  fetch(apiUrl)
    .then(function (response) {
      if (!response.ok) {
        throw new Error("Failed to fetch latest release");
      }
      return response.json();
    })
    .then(function (data) {
      var tag = data.tag_name || "";
      var version = tag.replace(/^v/i, "") || tag;
      var assets = Array.isArray(data.assets) ? data.assets : [];
      var parsed = [];
      var checksums = null;
      for (var i = 0; i < assets.length; i++) {
        var p = parseAsset(assets[i]);
        if (p) {
          parsed.push(p);
        }
        if (assets[i].name === "SHA256SUMS.txt") {
          checksums = assets[i].browser_download_url;
        }
      }

      if (latestVersionLabel && version) {
        latestVersionLabel.textContent = "Latest version: v" + version;
      }

      var os = detectOs();
      if (latestButton && os) {
        var choice = primaryChoice[os];
        var primary = findAsset(parsed, os, choice.arch, choice.kind);
        if (primary) {
          latestButton.href = primary.url;
          latestButton.removeAttribute("target");
          latestButton.textContent =
            "Download v" + version + " for " + osNames[os] + (os === "macos" ? " (Apple Silicon)" : "");
        }
      }

      if (groups) {
        if (parsed.length > 0) {
          renderGroups(groups, parsed, os);
        } else {
          renderPlainList(groups, assets);
        }
      }

      if (note && assets.length > 0) {
        note.textContent = "Download links point to files from the latest GitHub release.";
        if (checksums) {
          note.appendChild(document.createTextNode(" "));
          note.appendChild(link(checksums, "SHA-256 checksums"));
          note.appendChild(document.createTextNode("."));
        }
      }
    })
    .catch(function () {
      if (latestVersionLabel) {
        latestVersionLabel.textContent = "Latest version information is temporarily unavailable.";
      }
      if (note) {
        note.textContent = "Could not resolve download links automatically. Please use the GitHub releases page.";
      }
    });
}

document.addEventListener("DOMContentLoaded", function () {
  initDownloads();
  initReadme();
});
