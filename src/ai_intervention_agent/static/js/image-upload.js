let selectedImages = [];

function isImageItemActive(imageItem) {
  if (!imageItem) return false;
  return selectedImages.some(
    (img) => img === imageItem && img.id === imageItem.id,
  );
}

function dataTransferHasFiles(event) {
  const types =
    event && event.dataTransfer && event.dataTransfer.types
      ? event.dataTransfer.types
      : null;
  if (!types) return false;
  if (typeof types.includes === "function") return types.includes("Files");
  if (typeof types.contains === "function") return types.contains("Files");
  return Array.prototype.indexOf.call(types, "Files") !== -1;
}

function forEachClipboardEntry(collection, callback) {
  if (!collection) return;

  const iterator =
    typeof Symbol !== "undefined" ? collection[Symbol.iterator] : null;
  if (typeof iterator === "function") {
    for (const entry of collection) {
      callback(entry);
    }
    return;
  }

  const length = Number(collection.length);
  if (!Number.isFinite(length) || length <= 0) return;
  for (let i = 0; i < length; i += 1) {
    callback(collection[i]);
  }
}

function throttle(func, limit) {
  let inThrottle;
  return function (...args) {
    if (!inThrottle) {
      func.apply(this, args);
      inThrottle = true;
      setTimeout(() => (inThrottle = false), limit);
    }
  };
}

function rafUpdate(callback) {
  if (window.requestAnimationFrame) {
    requestAnimationFrame(callback);
  } else {
    setTimeout(callback, 16);
  }
}

const SUPPORTED_IMAGE_TYPES = [
  "image/jpeg",
  "image/jpg",
  "image/png",
  "image/gif",
  "image/webp",
  "image/bmp",
];
const MAX_IMAGE_SIZE = 10 * 1024 * 1024;
const MAX_IMAGE_COUNT = 10;
const MAX_IMAGE_DIMENSION = 1920;
const COMPRESS_QUALITY = 0.8;

function validateImageFile(file) {

  if (typeof ValidationUtils !== "undefined") {
    const result = ValidationUtils.validateImageFile(file);
    return result.errors;
  }

  const errors = [];
  if (!file || !file.type) {
    errors.push(t("validation.invalidFile"));
    return errors;
  }
  if (!SUPPORTED_IMAGE_TYPES.includes(file.type)) {
    errors.push(t("validation.unsupportedFormat", { type: file.type }));
  }
  if (file.size > MAX_IMAGE_SIZE) {
    const sizeMB = (file.size / 1024 / 1024).toFixed(2);
    const limitMB = (MAX_IMAGE_SIZE / 1024 / 1024).toFixed(0);
    errors.push(
      t("validation.fileSizeExceeded", { actual: sizeMB, limit: limitMB }),
    );
  }
  if (file.name && file.name.length > 255) {
    errors.push(t("validation.fileNameTooLong"));
  }
  return errors;
}

function sanitizeFileName(fileName) {

  if (typeof ValidationUtils !== "undefined") {
    return ValidationUtils.sanitizeFilename(fileName, 100);
  }

  return fileName
    .replace(/[<>:"/\\|?*]/g, "")
    .replace(/\s+/g, "_")
    .trim()
    .substring(0, 100);
}

const OBJECT_URL_MAX_AGE_MS = 20 * 60 * 1000;
const OBJECT_URL_CLEANUP_INTERVAL_MS = 5 * 60 * 1000;

let objectURLs = new Set();
let urlToFileMap = new WeakMap();
let urlCreationTime = new Map();
let objectURLCleanupIntervalId = null;
let objectURLLifecycleListenersInstalled = false;

function shouldRunObjectURLCleanupInterval() {
  if (typeof setInterval !== "function") return false;
  if (objectURLs.size === 0) return false;
  if (typeof document !== "undefined" && document.hidden === true) {
    return false;
  }
  return true;
}

function stopPeriodicCleanup() {
  if (objectURLCleanupIntervalId === null) return false;
  if (typeof clearInterval === "function") {
    clearInterval(objectURLCleanupIntervalId);
  }
  objectURLCleanupIntervalId = null;
  return true;
}

function stopPeriodicCleanupIfIdle() {
  if (objectURLs.size === 0) {
    stopPeriodicCleanup();
  }
}

function createObjectURL(file) {
  try {
    const url = URL.createObjectURL(file);
    objectURLs.add(url);
    urlToFileMap.set(file, url);
    urlCreationTime.set(url, Date.now());
    startPeriodicCleanup();

    return url;
  } catch (error) {
    console.error("createObjectURL failed:", error);
    return null;
  }
}

function revokeObjectURL(url) {
  if (!url) return;

  try {
    if (objectURLs.has(url)) {
      URL.revokeObjectURL(url);
      objectURLs.delete(url);
      urlCreationTime.delete(url);
      stopPeriodicCleanupIfIdle();
      console.debug(`Revoked object URL: ${url}`);
    }
  } catch (error) {
    console.error("Revoke object URL failed:", error);
  }
}

function cleanupAllObjectURLs() {
  console.debug(`Cleaning up ${objectURLs.size} object URLs`);
  const startTime = performance.now();

  for (const url of objectURLs) {
    try {
      URL.revokeObjectURL(url);
    } catch (error) {
      console.error(`Revoke URL failed: ${url}`, error);
    }
  }

  objectURLs.clear();
  urlCreationTime.clear();
  stopPeriodicCleanup();

  const endTime = performance.now();
  console.debug(
    `Object URL cleanup done in ${(endTime - startTime).toFixed(2)}ms`,
  );
}

// R1029: the preview URLs that a picture still attached is shown and enlarged with: the pictures of
// the composer and the ones parked for another task (taskImages, a switch back draws them again).
// A URL that ages out while it is in this set leaves the strip with broken thumbnails and the large
// view with nothing to load, for a picture that is still attached and still goes out with the answer
// (its File is sent, not its URL). Revoking frees nothing while the item holds the File, so only what
// nobody holds any more (a task that closed, a composer emptied without revoking) ages out.
function _previewUrlsInUse() {
  const inUse = new Set();
  const collect = (list) => {
    if (!Array.isArray(list)) return;
    for (let index = 0; index < list.length; index += 1) {
      if (!(index in list)) continue;
      const image = list[index];
      if (image && typeof image.previewUrl === "string") {
        inUse.add(image.previewUrl);
      }
    }
  };
  collect(selectedImages);
  if (typeof taskImages !== "undefined" && taskImages) {
    const taskIds = Object.keys(taskImages);
    for (let index = 0; index < taskIds.length; index += 1) {
      collect(taskImages[taskIds[index]]);
    }
  }
  return inUse;
}

function cleanupExpiredObjectURLs(now = Date.now()) {
  const expiredUrls = [];
  let inUse = null;

  for (const [url, creationTime] of urlCreationTime) {
    if (now - creationTime > OBJECT_URL_MAX_AGE_MS) {
      if (inUse === null) inUse = _previewUrlsInUse();
      if (!inUse.has(url)) expiredUrls.push(url);
    }
  }

  if (expiredUrls.length > 0) {
    console.debug(`Periodic cleanup: ${expiredUrls.length} expired object URLs`);
    const expiredUrlCount = expiredUrls.length;
    for (let index = 0; index < expiredUrlCount; index += 1) {
      revokeObjectURL(expiredUrls[index]);
    }
  }

  stopPeriodicCleanupIfIdle();
  return expiredUrls.length;
}

function startPeriodicCleanup() {
  if (objectURLCleanupIntervalId !== null) return objectURLCleanupIntervalId;
  if (!shouldRunObjectURLCleanupInterval()) return null;

  objectURLCleanupIntervalId = setInterval(() => {
    cleanupExpiredObjectURLs();
  }, OBJECT_URL_CLEANUP_INTERVAL_MS);
  return objectURLCleanupIntervalId;
}

function syncObjectURLCleanupWithVisibility() {
  if (typeof document !== "undefined" && document.hidden === true) {
    stopPeriodicCleanup();
    return;
  }
  cleanupExpiredObjectURLs();
  startPeriodicCleanup();
}

function setupObjectURLCleanupLifecycle() {
  if (objectURLLifecycleListenersInstalled) return false;
  objectURLLifecycleListenersInstalled = true;

  if (
    typeof document !== "undefined" &&
    typeof document.addEventListener === "function"
  ) {
    document.addEventListener(
      "visibilitychange",
      syncObjectURLCleanupWithVisibility,
    );
  }

  if (
    typeof window !== "undefined" &&
    typeof window.addEventListener === "function"
  ) {
    window.addEventListener("pageshow", syncObjectURLCleanupWithVisibility);
  }

  return true;
}

function _loadImageViaObjectURL(file) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    const url = createObjectURL(file);
    if (!url) {
      reject(new Error("createObjectURL failed"));
      return;
    }
    img.onload = () => {
      resolve({
        kind: "img",
        image: img,
        width: img.naturalWidth || img.width || 0,
        height: img.naturalHeight || img.height || 0,
        cleanup: () => revokeObjectURL(url),
      });
    };
    img.onerror = () => {
      revokeObjectURL(url);
      reject(new Error("image decode failed"));
    };
    img.src = url;
  });
}

async function decodeImageSource(file) {

  if (typeof createImageBitmap === "function") {
    try {
      const bmp = await createImageBitmap(file);
      return {
        kind: "bitmap",
        image: bmp,
        width: bmp.width,
        height: bmp.height,
        cleanup: () => {
          try {
            bmp.close();
          } catch (_) {

          }
        },
      };
    } catch (_) {

    }
  }
  return _loadImageViaObjectURL(file);
}

async function compressImage(file) {

  if (file.type === "image/svg+xml" || file.type === "image/gif") {
    return file;
  }

  const MAX_RETURN_BYTES = 2 * 1024 * 1024;
  const forceCompress = file.size > MAX_RETURN_BYTES;

  const isLargeFile = file.size > 5 * 1024 * 1024;

  const canvas = document.createElement("canvas");
  // R1016: a canvas without alpha starts out black, so every transparent pixel drawn on it turns
  // black. PNG and WebP can both be transparent, and a WebP is exported as a WebP, which can carry
  // it; JPEG and BMP cannot.
  const ctx = canvas.getContext("2d", {
    alpha: file.type === "image/png" || file.type === "image/webp",
    willReadFrequently: false,
  });
  if (!ctx) {
    return file;
  }

  let decoded;
  try {
    decoded = await decodeImageSource(file);
  } catch (_) {
    // R949: every format that gets here is one a browser decodes, so a file it cannot decode is
    // damaged; refused as the VS Code panel refuses it, not sent to the agent as an image.
    throw new Error(t("status.imageUndecodable"));
  }

  return new Promise((resolve) => {

    let cleaned = false;
    const safeResolve = (val) => {
      if (!cleaned) {
        cleaned = true;
        try {
          decoded.cleanup();
        } catch (_) {

        }
      }
      resolve(val);
    };

    let width = decoded.width || 0;
    let height = decoded.height || 0;
    if (!width || !height) {

      safeResolve(file);
      return;
    }

    const originalArea = width * height;

    let maxDimension = MAX_IMAGE_DIMENSION;
    if (forceCompress || isLargeFile || originalArea > 4000000) {

      maxDimension = Math.min(MAX_IMAGE_DIMENSION, 1200);
    }

    if (width > maxDimension || height > maxDimension) {
      const ratio = Math.min(maxDimension / width, maxDimension / height);
      width = Math.floor(width * ratio);
      height = Math.floor(height * ratio);
    }

    let currentWidth = width;
    let currentHeight = height;

    canvas.width = currentWidth;
    canvas.height = currentHeight;

    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";

    let quality = COMPRESS_QUALITY;
    if (isLargeFile) {
      quality = Math.max(0.6, COMPRESS_QUALITY - 0.2);
    }
    if (forceCompress) {
      quality = Math.min(quality, 0.75);
    }

    const mimeCandidates = [];
    if (file.type === "image/png") {
      if (forceCompress || isLargeFile || originalArea > 4000000) {
        mimeCandidates.push("image/webp", "image/jpeg");
      } else {
        mimeCandidates.push("image/png");
      }
    } else if (file.type === "image/webp") {
      mimeCandidates.push("image/webp", "image/jpeg");
    } else {
      if (forceCompress) {
        mimeCandidates.push("image/webp", "image/jpeg");
      } else {
        mimeCandidates.push("image/jpeg");
      }
    }

    const getExtensionForMime = (mimeType) => {
      if (mimeType === "image/png") return ".png";
      if (mimeType === "image/webp") return ".webp";
      if (mimeType === "image/jpeg") return ".jpg";
      return null;
    };

    const replaceExtension = (filename, newExt) => {
      if (!filename || !newExt) return filename;
      const safeName = sanitizeFileName(filename);
      const withoutExt = safeName.replace(/\.[^/.]+$/, "");
      return `${withoutExt}${newExt}`;
    };

    const logCompression = (blob, finalName) => {
      try {
        const ratio = ((1 - blob.size / file.size) * 100).toFixed(1);
        console.debug(
          `Image compression: ${file.name} ${(file.size / 1024).toFixed(2)}KB → ${(
            blob.size / 1024
          ).toFixed(2)}KB (ratio: ${ratio}%) out: ${finalName}`,
        );
      } catch (_) {

      }
    };

    let attempt = 0;
    const MAX_ATTEMPTS = 8;

    const tryToBlob = (mimeIndex) => {
      const outType = mimeCandidates[mimeIndex];
      if (!outType) {
        safeResolve(file);
        return;
      }

      canvas.toBlob(
        (blob) => {
          if (!blob) return tryToBlob(mimeIndex + 1);

          if (!blob.type) return tryToBlob(mimeIndex + 1);

          const finalMimeType = blob.type || outType;
          const ext = getExtensionForMime(finalMimeType);
          const finalName = ext ? replaceExtension(file.name, ext) : file.name;

          const compressedFile = new File([blob], finalName, {
            type: finalMimeType,
            lastModified: file.lastModified,
          });

          if (!forceCompress) {
            if (blob.size < file.size) {
              logCompression(blob, finalName);
              safeResolve(compressedFile);
            } else {
              safeResolve(file);
            }
            return;
          }

          if (blob.size <= MAX_RETURN_BYTES) {
            logCompression(blob, finalName);
            safeResolve(compressedFile);
            return;
          }

          attempt++;
          if (attempt >= MAX_ATTEMPTS) {
            console.warn(
              `Image compression: max attempts reached but still above ${(
                MAX_RETURN_BYTES /
                1024 /
                1024
              ).toFixed(1)}MB; returning current compressed version`,
            );
            logCompression(blob, finalName);
            safeResolve(compressedFile);
            return;
          }

          if (quality > 0.55) {
            quality = Math.max(0.55, quality - 0.1);
            return tryToBlob(0);
          }

          const nextWidth = Math.max(320, Math.floor(currentWidth * 0.85));
          const nextHeight = Math.max(320, Math.floor(currentHeight * 0.85));
          if (nextWidth === currentWidth && nextHeight === currentHeight) {
            logCompression(blob, finalName);
            safeResolve(compressedFile);
            return;
          }

          currentWidth = nextWidth;
          currentHeight = nextHeight;
          canvas.width = currentWidth;
          canvas.height = currentHeight;
          ctx.imageSmoothingEnabled = true;
          ctx.imageSmoothingQuality = "high";

          rafUpdate(() => {
            ctx.drawImage(decoded.image, 0, 0, currentWidth, currentHeight);
            tryToBlob(0);
          });
        },
        outType,
        quality,
      );
    };

    rafUpdate(() => {
      ctx.drawImage(decoded.image, 0, 0, currentWidth, currentHeight);
      tryToBlob(0);
    });
  });
}

// R1019: why a file was not added, kept by file. Every refusal is shown for an instant and then the
// summary of the upload replaces it; the summary (of one file since R736, of a batch since R1019)
// repeats the reasons from here. Keyed by the file, not "the last one reported": uploads can
// overlap, and a reason must stay with the file it was for.
const _failureReasonByFile = new WeakMap();

// R950: ``reason`` is what the summary repeats ("处理 x 失败：{reason}") when the message shown
// already wraps it ("图片处理失败: {reason}"), so that "failed" is not said twice.
function _reportImageFailure(file, message, reason) {
  if (file !== null && typeof file === "object") {
    _failureReasonByFile.set(file, reason || message);
  }
  showStatus(message, "error");
}

// R1019: why none of the files of a batch was added: the distinct reasons in the order of the
// files, at most three (each can be a sentence), so that the message stays a message.
const MAX_BATCH_FAILURE_REASONS = 3;

function _batchFailureReasons(files) {
  const reasons = [];
  for (let index = 0; index < files.length; index += 1) {
    const reason = _failureReasonByFile.get(files[index]);
    if (reason && !reasons.includes(reason)) reasons.push(reason);
  }
  const shown = reasons.slice(0, MAX_BATCH_FAILURE_REASONS).join("; ");
  return reasons.length > MAX_BATCH_FAILURE_REASONS ? `${shown}; …` : shown;
}

// R945: a task switch during the compression parks the composer (saveComposerState keeps copies of
// its images in taskImages, and a switch back restores copies of those), so the item being
// compressed is no longer the one listed. The copies with its id take the compressed file, or the
// original would go out (up to 10 MB, where the compression keeps an image to 2 MB).
function _imageCopiesWithId(imageId) {
  const copies = [];
  const collect = (list) => {
    const count = list && Number.isFinite(list.length) ? list.length : 0;
    for (let index = 0; index < count; index += 1) {
      if (!(index in list)) continue;
      const image = list[index];
      if (image && image.id === imageId) copies.push(image);
    }
  };
  collect(selectedImages);
  if (typeof taskImages !== "undefined" && taskImages) {
    const taskIds = Object.keys(taskImages);
    for (let index = 0; index < taskIds.length; index += 1) {
      collect(taskImages[taskIds[index]]);
    }
  }
  return copies;
}

function adoptCompressedImageCopies(imageId, processedFile) {
  const copies = _imageCopiesWithId(imageId);
  if (copies.length === 0) return;
  const previewUrl = createObjectURL(processedFile);
  for (let index = 0; index < copies.length; index += 1) {
    const copy = copies[index];
    copy.file = processedFile;
    copy.size = processedFile.size;
    copy.processing = null;
    if (previewUrl) copy.previewUrl = previewUrl;
    if (isImageItemActive(copy)) renderImagePreview(copy, false);
  }
  updateImageCounter();
}

// R947: an answer waits for its images that are still being compressed (at most timeoutMs), or
// their originals would go out. Returns the images to send as they are then, at the same indexes:
// the copy with the same id (R945 hands the copies the compressed file), and nothing for one
// removed meanwhile or that could not be processed.
async function waitForImageProcessing(images, timeoutMs = 10000) {
  const count = images && Number.isFinite(images.length) ? images.length : 0;
  const pending = [];
  for (let index = 0; index < count; index += 1) {
    if (index in images && images[index] && images[index].processing) {
      pending.push(Promise.resolve(images[index].processing).catch(() => null));
    }
  }
  if (pending.length === 0) return images;
  let timer = null;
  await Promise.race([
    Promise.all(pending),
    new Promise((resolve) => {
      timer = setTimeout(resolve, timeoutMs);
    }),
  ]);
  if (timer) clearTimeout(timer);
  const toSend = new Array(count);
  for (let index = 0; index < count; index += 1) {
    if (!(index in images)) continue;
    const image = images[index];
    if (!image || !image.processing) {
      toSend[index] = image;
      continue;
    }
    const copies = _imageCopiesWithId(image.id);
    if (copies.length > 0) toSend[index] = copies[0];
  }
  return toSend;
}

// R945: the image could not be processed; a copy parked for another task must not go out with it.
// Returns whether there was a copy (an image the user removed meanwhile has none).
function dropImageCopies(imageId) {
  if (_imageCopiesWithId(imageId).length === 0) return false;
  const keep = (list) => {
    const kept = [];
    const count = list && Number.isFinite(list.length) ? list.length : 0;
    for (let index = 0; index < count; index += 1) {
      if (!(index in list)) continue;
      const image = list[index];
      if (!image || image.id !== imageId) kept.push(image);
    }
    return kept;
  };
  if (typeof taskImages !== "undefined" && taskImages) {
    const taskIds = Object.keys(taskImages);
    for (let index = 0; index < taskIds.length; index += 1) {
      const taskId = taskIds[index];
      if (Array.isArray(taskImages[taskId])) taskImages[taskId] = keep(taskImages[taskId]);
    }
  }
  if (selectedImages.some((image) => image && image.id === imageId)) {
    selectedImages = keep(selectedImages);
    const previewElement = document.getElementById(`preview-${imageId}`);
    if (previewElement) previewElement.remove();
    updateImageCounter();
    updateImagePreviewVisibility();
  }
  return true;
}

async function addImageToList(file) {
  // The reason of an earlier try with this very object (a file picked again) is stale.
  _failureReasonByFile.delete(file);

  if (selectedImages.length >= MAX_IMAGE_COUNT) {
    _reportImageFailure(file, t("status.maxImages", { count: MAX_IMAGE_COUNT }));
    return false;
  }

  const errors = validateImageFile(file);
  if (errors.length > 0) {
    _reportImageFailure(file, errors.join("; "));
    return false;
  }

  // R1021: a file picked again is the same file when it has the size the file had when it was picked.
  // ``size`` of an item becomes the size of the shrunk picture once that is ready, so comparing it
  // let a shrunk picture in a second time (and refused a different file of that size).
  const isDuplicate = selectedImages.some(
    (img) =>
      img.name === file.name &&
      (img.originalSize !== undefined ? img.originalSize : img.size) ===
        file.size &&
      img.lastModified === file.lastModified,
  );
  if (isDuplicate) {
    _reportImageFailure(file, t("status.imageDuplicate"));
    return false;
  }

  const imageId = Date.now() + Math.random();
  let imageItem = null;

  try {

    const timestamp = Date.now();
    imageItem = {
      id: imageId,
      file: file,
      name: file.name,
      size: file.size,
      // R1021: ``size`` is replaced by the size of the shrunk picture; this stays what was picked.
      originalSize: file.size,
      base64: null,
      timestamp: timestamp,
      lastModified: file.lastModified,
    };

    selectedImages.push(imageItem);
    renderImagePreview(imageItem, true);
    updateImageCounter();
    // R1019: the placeholder with the spinner is in the strip, and the strip is shown now, not when
    // the whole batch is done: shrinking a large photo takes a second or more, ten of them several
    // seconds, and until then a picked file looked as if nothing had happened.
    updateImagePreviewVisibility();

    // R947: kept on the item (and on the copies a task switch makes of it) so that an answer can
    // wait for it (waitForImageProcessing).
    imageItem.processing = compressImage(file);
    const processedFile = await imageItem.processing;
    if (!isImageItemActive(imageItem)) {
      adoptCompressedImageCopies(imageId, processedFile);
      return false;
    }

    imageItem.file = processedFile;
    imageItem.size = processedFile.size;
    imageItem.processing = null;

    const previewUrl = createObjectURL(processedFile);
    if (previewUrl) {
      imageItem.previewUrl = previewUrl;
    } else {
      throw new Error("createObjectURL failed for preview");
    }

    renderImagePreview(imageItem, false);

    console.debug(
      "Image added:",
      file.name,
      `(${(imageItem.size / 1024).toFixed(2)}KB)`,
    );
    return true;
  } catch (error) {
    if (!isImageItemActive(imageItem)) {
      if (dropImageCopies(imageId)) {
        _reportImageFailure(
          file,
          t("status.imageError", { reason: error.message }),
          error.message,
        );
      }
      return false;
    }

    console.error("Image processing failed:", error);
    _reportImageFailure(
      file,
      t("status.imageError", { reason: error.message }),
      error.message,
    );

    let failureRemoval = null;
    try {
      failureRemoval = prepareImageRemoval(imageId, true);
      const failed = failureRemoval ? failureRemoval.imageToRemove : null;
      if (
        failed &&
        failed.previewUrl &&
        failed.previewUrl.startsWith("blob:")
      ) {
        revokeObjectURL(failed.previewUrl);
      }
    } catch (_) {

    }

    if (failureRemoval) selectedImages = failureRemoval.nextImages;
    const previewElement = document.getElementById(`preview-${imageId}`);
    if (previewElement) {
      previewElement.remove();
    }
    updateImageCounter();
    updateImagePreviewVisibility();
    return false;
  }
}

function renderImagePreview(imageItem, isLoading = false) {
  rafUpdate(() => {
    if (!isImageItemActive(imageItem)) {
      return;
    }

    const previewContainer = document.getElementById("image-previews");
    if (!previewContainer) {
      console.error(
        "Image preview container #image-previews not found; cannot render",
      );
      return;
    }
    let previewElement = document.getElementById(`preview-${imageItem.id}`);

    if (!previewElement) {
      previewElement = document.createElement("div");
      previewElement.id = `preview-${imageItem.id}`;
      previewElement.className = "image-preview-item";
      previewContainer.appendChild(previewElement);
    }

    const replacePreviewChildren = (container, built) => {
      const fragment = document.createDocumentFragment();
      while (built.firstChild) {
        fragment.appendChild(built.firstChild);
      }
      DOMSecurity.replaceContent(container, fragment);
    };

    const newPreviewElement = DOMSecurity.createImagePreview(
      imageItem,
      isLoading,
    );
    replacePreviewChildren(previewElement, newPreviewElement);

    if (!isLoading && imageItem.previewUrl) {

      const img = new Image();
      img.onload = () => {
        rafUpdate(() => {
          if (!isImageItemActive(imageItem)) {
            return;
          }
          const currentPreviewElement = document.getElementById(
            `preview-${imageItem.id}`,
          );
          if (!currentPreviewElement) {
            return;
          }
          const updatedPreviewElement = DOMSecurity.createImagePreview(
            imageItem,
            false,
          );
          replacePreviewChildren(currentPreviewElement, updatedPreviewElement);
        });
      };
      img.src = imageItem.previewUrl;
    }
  });
}

function prepareImageRemoval(imageId, strictId = false) {
  let nextImages = null;
  let imageToRemove = null;
  for (let i = 0; i < selectedImages.length; i += 1) {
    const image = selectedImages[i];
    const matches = strictId ? image.id === imageId : image.id == imageId;
    if (matches) {
      if (imageToRemove === null) imageToRemove = image;
      if (nextImages === null) nextImages = selectedImages.slice(0, i);
    } else if (nextImages !== null) {
      nextImages.push(image);
    }
  }
  if (nextImages === null) return null;
  return { imageToRemove, nextImages };
}

function removeImage(imageId) {

  const removal = prepareImageRemoval(imageId);
  const imageToRemove = removal ? removal.imageToRemove : null;
  if (
    imageToRemove &&
    imageToRemove.previewUrl &&
    imageToRemove.previewUrl.startsWith("blob:")
  ) {
    revokeObjectURL(imageToRemove.previewUrl);
  }

  if (removal) selectedImages = removal.nextImages;
  const previewElement = document.getElementById(`preview-${imageId}`);
  if (previewElement) {
    previewElement.remove();
  }
  updateImageCounter();
  updateImagePreviewVisibility();
}

function clearAllImages() {

  const selectedImageCount = selectedImages.length;
  for (let index = 0; index < selectedImageCount; index += 1) {
    if (!(index in selectedImages)) continue;
    const img = selectedImages[index];
    if (img.previewUrl && img.previewUrl.startsWith("blob:")) {
      revokeObjectURL(img.previewUrl);
    }
  }

  selectedImages = [];
  const previewContainer = document.getElementById("image-previews");

  DOMSecurity.clearContent(previewContainer);
  updateImageCounter();
  updateImagePreviewVisibility();

  if (window.gc && typeof window.gc === "function") {
    setTimeout(() => window.gc(), 1000);
  }

  console.debug("All images cleared; memory released");
}

function cleanupOnPageExit(event) {
  if (event && event.persisted === true) {
    stopPeriodicCleanup();
    return;
  }

  try {
    if (hourglassAnimation) {
      hourglassAnimation.destroy();
      hourglassAnimation = null;
    }
  } catch (e) {

  }
  try {
    const container = document.getElementById("hourglass-lottie");
    if (container) container.textContent = "";
  } catch (e) {

  }

  cleanupAllObjectURLs();
  clearAllImages();
}

setupObjectURLCleanupLifecycle();

window.addEventListener("pagehide", cleanupOnPageExit);

function updateImageCounter() {
  const countElement = document.getElementById("image-count");
  if (countElement) {
    countElement.textContent = selectedImages.length;
  }
}

function updateImagePreviewVisibility() {
  const container = document.getElementById("image-preview-container");
  if (!container) return;

  if (selectedImages.length > 0) {
    container.classList.remove("hidden");
    container.classList.add("visible");
  } else {
    container.classList.add("hidden");
    container.classList.remove("visible");
  }
}

async function handleFileUpload(pickedFiles) {
  const files = [];
  const pickedCount = pickedFiles ? pickedFiles.length : 0;
  for (let index = 0; index < pickedCount; index += 1) {
    files.push(pickedFiles[index]);
  }
  const fileCount = files.length;
  const maxConcurrent = 3;
  let processed = 0;
  let successful = 0;

  if (fileCount > 1) {
    showStatus(
      t("status.processingBatch", { count: fileCount }),
      "info",
    );
  }

  for (let i = 0; i < fileCount; i += maxConcurrent) {
    const batchEnd = Math.min(i + maxConcurrent, fileCount);
    const batchPromises = [];

    for (let j = i; j < batchEnd; j += 1) {
      const file = files[j];
      batchPromises.push(
        (async () => {
          try {
            const success = await addImageToList(file);
            if (success) successful++;
            processed++;

            if (fileCount > 1) {
              showStatus(
                t("status.processProgress", {
                  done: processed,
                  total: fileCount,
                }),
                "info",
              );
            }

            return success;
          } catch (error) {
            console.error("File processing failed:", file.name, error);
            processed++;
            return false;
          }
        })(),
      );
    }

    await Promise.all(batchPromises);

    if (batchEnd < fileCount) {
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
  }

  updateImagePreviewVisibility();

  if (fileCount > 1) {
    // R1019: a batch of which nothing was added says why (the count alone said "0/5" and the
    // reasons shown one by one were gone); a batch with files added, or one that was only
    // cancelled (nothing to say), keeps the count.
    const reasons = successful === 0 ? _batchFailureReasons(files) : "";
    if (reasons) {
      showStatus(
        t("status.batchFailed", { total: fileCount, reasons }),
        "error",
      );
    } else {
      showStatus(
        t("status.batchComplete", { successful, total: fileCount }),
        successful > 0 ? "success" : "error",
      );
    }
  } else if (fileCount === 1) {
    const file = files[0];
    const filename = file && file.name ? file.name : "";
    const reason = _failureReasonByFile.get(file);
    if (successful > 0) {
      showStatus(t("status.fileProcessSuccess", { filename }), "success");
    } else if (reason) {
      showStatus(t("status.fileProcessFailed", { filename, reason }), "error");
    }
  }
}

function initializeDragAndDrop() {
  if (typeof window.__aiInterventionAgentDragDropCleanup === "function") {
    try {
      window.__aiInterventionAgentDragDropCleanup();
    } catch (_) {

    }
  }

  const textarea = document.getElementById("feedback-text");
  const dragOverlay = document.getElementById("drag-overlay");

  if (!textarea || !dragOverlay) {
    const missing = [];
    if (!textarea) missing.push("#feedback-text");
    if (!dragOverlay) missing.push("#drag-overlay");
    console.debug(
      `Image drag-and-drop skipped: ${missing.join(", ")} unavailable`,
    );
    return false;
  }

  let dragCounter = 0;
  let dragTimer = null;
  const listenerEntries = [];

  const addDocumentListener = (type, handler, options) => {
    document.addEventListener(type, handler, options);
    listenerEntries.push({ type, handler, options });
  };

  const preventDefaultListenerOptions = { passive: false };
  addDocumentListener("dragenter", preventDefaults, preventDefaultListenerOptions);
  addDocumentListener("dragover", preventDefaults, preventDefaultListenerOptions);
  addDocumentListener("dragleave", preventDefaults, preventDefaultListenerOptions);
  addDocumentListener("drop", preventDefaults, preventDefaultListenerOptions);

  function preventDefaults(e) {
    if (!dataTransferHasFiles(e)) return;
    e.preventDefault();
    e.stopPropagation();
  }

  const throttledFileDragEnter = throttle((e) => {
    dragCounter++;
    rafUpdate(() => {
      dragOverlay.classList.remove("hidden");
      textarea.classList.add("textarea-drag-over");
    });
  }, 100);

  const throttledFileDragLeave = throttle((e) => {
    dragCounter--;
    if (dragCounter <= 0) {
      dragCounter = 0;
      clearTimeout(dragTimer);
      dragTimer = setTimeout(() => {
        rafUpdate(() => {
          dragOverlay.classList.add("hidden");
          textarea.classList.remove("textarea-drag-over");
        });
      }, 100);
    }
  }, 50);

  const throttledFileDragOver = throttle((e) => {
    e.dataTransfer.dropEffect = "copy";
  }, 50);

  const dragEnterHandler = (e) => {
    if (!dataTransferHasFiles(e)) return;
    throttledFileDragEnter(e);
  };

  const dragLeaveHandler = (e) => {
    if (!dataTransferHasFiles(e)) return;
    throttledFileDragLeave(e);
  };

  const dragOverHandler = (e) => {
    if (!dataTransferHasFiles(e)) return;
    throttledFileDragOver(e);
  };

  const dropHandler = function (e) {
    dragCounter = 0;
    clearTimeout(dragTimer);

    rafUpdate(() => {
      dragOverlay.classList.add("hidden");
      textarea.classList.remove("textarea-drag-over");
    });

    const files = e && e.dataTransfer ? e.dataTransfer.files : null;
    if (!files || files.length === 0) return;

    // R1064: a drop adds what fits, as picking and pasting do, and then says once that the strip
    // is full. It used to refuse the whole drop above the limit (eight pictures in the strip, five
    // dropped: none of the five came in although two would have fitted). A strip that is full
    // says so at once. The list of a drop is emptied when the event is over, so it is read now.
    const limitMessage = t("status.maxImages", { count: MAX_IMAGE_COUNT });
    if (selectedImages.length >= MAX_IMAGE_COUNT) {
      showStatus(limitMessage, "error");
      return;
    }

    const dropped = [];
    for (let index = 0; index < files.length; index += 1) {
      dropped.push(files[index]);
    }

    // The limit is said only if a file was refused because the strip was full (the reason R1019
    // keeps for it): a PDF refused for being no picture does not make the limit the thing to say.
    Promise.resolve(handleFileUpload(dropped)).then(() => {
      for (let index = 0; index < dropped.length; index += 1) {
        if (_failureReasonByFile.get(dropped[index]) === limitMessage) {
          showStatus(limitMessage, "error");
          return;
        }
      }
    });
  };

  addDocumentListener("dragenter", dragEnterHandler);
  addDocumentListener("dragleave", dragLeaveHandler);
  addDocumentListener("dragover", dragOverHandler);
  addDocumentListener("drop", dropHandler);

  function cleanupDragAndDrop() {
    const listenerEntryCount = listenerEntries.length;
    for (let index = 0; index < listenerEntryCount; index += 1) {
      if (!(index in listenerEntries)) continue;
      const entry = listenerEntries[index];
      document.removeEventListener(entry.type, entry.handler, entry.options);
    }
    clearTimeout(dragTimer);
    dragCounter = 0;
    dragOverlay.classList.add("hidden");
    textarea.classList.remove("textarea-drag-over");
    if (window.__aiInterventionAgentDragDropCleanup === cleanupDragAndDrop) {
      window.__aiInterventionAgentDragDropCleanup = null;
    }
  }

  window.__aiInterventionAgentDragDropCleanup = cleanupDragAndDrop;

  return true;
}

function initializePasteFunction() {
  const textarea = document.getElementById("feedback-text");

  const dataUriToFile = (dataUri) => {
    try {
      const match = /^data:(image\/[a-zA-Z0-9.+-]+);base64,(.+)$/.exec(dataUri);
      if (!match) return null;

      const mime = match[1];
      const base64 = match[2].replace(/\s+/g, "");

      if (base64.length > 15 * 1024 * 1024) {
        console.warn("Clipboard data URI too large; skipped");
        return null;
      }

      const binaryString = atob(base64);
      const bytes = new Uint8Array(binaryString.length);
      for (let i = 0; i < binaryString.length; i++) {
        bytes[i] = binaryString.charCodeAt(i);
      }

      let ext = "png";
      if (mime === "image/jpeg") ext = "jpg";
      else if (mime === "image/webp") ext = "webp";
      else if (mime === "image/png") ext = "png";
      const filename = `pasted-image-${Date.now()}.${ext}`;
      return new File([bytes], filename, {
        type: mime,
        lastModified: Date.now(),
      });
    } catch (err) {
      console.warn("Failed to parse clipboard data URI image:", err);
      return null;
    }
  };

  try {
    if (window.__aiInterventionAgentPasteHandler) {
      document.removeEventListener(
        "paste",
        window.__aiInterventionAgentPasteHandler,
      );
    }
  } catch (_) {

  }

  const pasteHandler = async function (e) {
    const clipboardData = e.clipboardData;
    if (!clipboardData) return;

    if (!textarea || document.activeElement !== textarea) return;

    const filesToAdd = [];
    let matches = [];

    forEachClipboardEntry(clipboardData.items, (item) => {
      if (!item) return;
      if (item.kind !== "file") return;
      if (!item.type || !item.type.startsWith("image/")) return;

      const file = item.getAsFile();
      if (file) filesToAdd.push(file);
    });

    if (filesToAdd.length === 0) {
      forEachClipboardEntry(clipboardData.files, (file) => {
        if (file && file.type && file.type.startsWith("image/")) {
          filesToAdd.push(file);
        }
      });
    }

    if (filesToAdd.length === 0) {
      const html = clipboardData.getData("text/html") || "";
      const text =
        clipboardData.getData("text/plain") ||
        clipboardData.getData("text") ||
        "";
      const combined = `${html}\n${text}`;

      const dataUriRegex =
        /data:image\/[a-zA-Z0-9.+-]+;base64,[A-Za-z0-9+/=\s]+/g;
      matches = combined.match(dataUriRegex) || [];

      for (const dataUri of matches.slice(0, MAX_IMAGE_COUNT)) {
        const file = dataUriToFile(dataUri);
        if (file) filesToAdd.push(file);
      }
    }

    if (filesToAdd.length === 0) return;

    const rawPastedText =
      clipboardData.getData("text/plain") ||
      clipboardData.getData("text") ||
      "";
    const pastedText = rawPastedText.trim();
    const dataUriText = pastedText.replace(/\s+/g, "");
    const dataUriOnly =
      matches.length > 0 &&
      /^data:image\/[a-zA-Z0-9.+-]+;base64,[A-Za-z0-9+/=]+$/i.test(dataUriText);

    if (!pastedText || dataUriOnly) {
      e.preventDefault();
    }

    let added = 0;
    for (const file of filesToAdd) {
      const ok = await addImageToList(file);
      if (ok) added++;
    }

    updateImagePreviewVisibility();
    if (added > 0) {
      showStatus(t("status.clipboardAdded", { count: added }), "success");
    }
  };

  window.__aiInterventionAgentPasteHandler = pasteHandler;
  document.addEventListener("paste", pasteHandler);
}

function initializeFileSelection() {
  const fileInput = document.getElementById("file-upload-input");
  const uploadBtn = document.getElementById("upload-image-btn");

  if (!fileInput || !uploadBtn) {
    console.debug(
      "Image file selection skipped: upload controls unavailable",
    );
    return false;
  }

  if (!uploadBtn.dataset.aiiaImageUploadWired) {
    uploadBtn.dataset.aiiaImageUploadWired = "1";
    uploadBtn.addEventListener("click", () => {
      if (typeof fileInput.click === "function") {
        fileInput.click();
      }
    });
  }

  if (!fileInput.dataset.aiiaImageUploadWired) {
    fileInput.dataset.aiiaImageUploadWired = "1";
    fileInput.addEventListener("change", (e) => {
      const target = e && e.target ? e.target : fileInput;
      if (target.files && target.files.length > 0) {
        handleFileUpload(target.files);

        target.value = "";
      }
    });
  }

  return true;
}

let _imageModalPreviouslyFocusedElement = null;
let _imageModalKeydownHandlersAttached = false;
// R903: who opened the image that is showing ("prompt": an image of the agent's message, "": one the
// user attached), and which opening a late ``load`` event belongs to.
let _imageModalSource = "";
let _imageModalOpenSerial = 0;

function _imageModalBackgroundClickHandler(e) {
  const modal = document.getElementById("image-modal");
  if (e.target === modal) {
    closeImageModal();
  }
}

function _imageModalTabTrapHandler(event) {

  if (event.key !== "Tab") return;
  const closeBtn = document.querySelector(".image-modal-close");
  if (!closeBtn) return;
  event.preventDefault();
  try {
    closeBtn.focus();
  } catch (_e) {

  }
}

function _initImageModalOnce() {

  const modal = document.getElementById("image-modal");
  if (!modal || modal.dataset.aiiaInited === "1") return;
  modal.addEventListener("click", _imageModalBackgroundClickHandler);
  const closeBtn = modal.querySelector(".image-modal-close");
  if (closeBtn) {
    closeBtn.addEventListener("click", closeImageModal);
  }
  modal.dataset.aiiaInited = "1";
}
if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", _initImageModalOnce);
} else {
  _initImageModalOnce();
}

function _attachImageModalKeydownHandlers() {
  if (_imageModalKeydownHandlersAttached) return;
  document.addEventListener("keydown", handleModalKeydown);
  document.addEventListener("keydown", _imageModalTabTrapHandler);
  _imageModalKeydownHandlersAttached = true;
}

function _detachImageModalKeydownHandlers() {
  if (!_imageModalKeydownHandlersAttached) return;
  document.removeEventListener("keydown", handleModalKeydown);
  document.removeEventListener("keydown", _imageModalTabTrapHandler);
  _imageModalKeydownHandlersAttached = false;
}

function _getImageModalPartsForOpen() {
  const modal = document.getElementById("image-modal");
  const modalImage = document.getElementById("modal-image");
  const modalInfo = document.getElementById("modal-info");

  if (!modal || !modalImage || !modalInfo) {
    const missing = [];
    if (!modal) missing.push("#image-modal");
    if (!modalImage) missing.push("#modal-image");
    if (!modalInfo) missing.push("#modal-info");
    console.debug(`Image modal open skipped: ${missing.join(", ")} unavailable`);
    return null;
  }

  return { modal, modalImage, modalInfo };
}

// R903: what the caption under the large image says.  An image the user attached has a file size to
// tell: ``name (12.3 KB)``.  An image of the agent's message has none (the page holds a link to it,
// not a file), so its caption gives the pixels the browser read from it, ``name (1280 × 720 px)``,
// as soon as the image has loaded; until then, and if it never does, the name alone.
function _setImageModalCaption(modalImage, modalInfo, name, size, serial) {
  if (typeof size === "number" && Number.isFinite(size)) {
    const _formatNum =
      (window.AIIA_I18N && window.AIIA_I18N.formatNumber) ||
      function (n) {
        return Number(n).toFixed(2);
      };
    modalInfo.textContent = t("status.sizeLabelKB", {
      name: name,
      size: _formatNum(size / 1024, { maximumFractionDigits: 2 }),
    });
    return;
  }

  const label = name || t("page.imagePreview");
  modalInfo.textContent = label;

  // ``complete`` is what says the pixels are the ones of this image: while a new ``src`` is still
  // loading, ``naturalWidth`` can still be the one of the image the element held before.
  const showPixels = () => {
    const width = Number(modalImage.naturalWidth);
    const height = Number(modalImage.naturalHeight);
    if (!modalImage.complete || !(width > 0) || !(height > 0)) return false;
    modalInfo.textContent = t("status.imageDimensionsLabel", {
      name: label,
      width: String(Math.round(width)),
      height: String(Math.round(height)),
    });
    return true;
  };
  if (showPixels() || typeof modalImage.addEventListener !== "function") return;
  modalImage.addEventListener(
    "load",
    () => {
      if (serial === _imageModalOpenSerial) showPixels();
    },
    { once: true },
  );
}

// ``size`` is the file size in bytes of an image the user attached; leave it out for an image of the
// agent's message and pass ``{ source: "prompt" }``, so that it is closed again when that message is
// written again (``closeImageModalFromPrompt``).
function openImageModal(base64, name, size, options) {
  const parts = _getImageModalPartsForOpen();
  if (!parts) return false;

  const { modal, modalImage, modalInfo } = parts;
  const wasAlreadyOpen = modal.classList.contains("show");
  const imageName = typeof name === "string" ? name : "";

  _imageModalOpenSerial += 1;
  _imageModalSource = options && options.source === "prompt" ? "prompt" : "";

  modalImage.src = base64;
  modalImage.alt = imageName;
  _setImageModalCaption(
    modalImage,
    modalInfo,
    imageName,
    size,
    _imageModalOpenSerial,
  );

  if (!wasAlreadyOpen) {
    _imageModalPreviouslyFocusedElement = document.activeElement;
  }

  modal.removeAttribute("hidden");
  modal.classList.add("show");

  _attachImageModalKeydownHandlers();

  const closeBtn = modal.querySelector(".image-modal-close");
  if (!wasAlreadyOpen && closeBtn) {
    try {
      closeBtn.focus();
    } catch (_e) {

    }
  }

  return true;
}

function closeImageModal() {
  const modal = document.getElementById("image-modal");
  if (modal) {
    modal.classList.remove("show");

    modal.setAttribute("hidden", "");
  } else {
    console.debug("Image modal close skipped: #image-modal unavailable");
  }

  _detachImageModalKeydownHandlers();

  // R903: nothing is open any more, so a ``load`` that is still on its way has no caption to write,
  // and the element lets go of the image: up to 8 MB that nobody is looking at, and the pixels of
  // the next image cannot be read off this one.
  _imageModalOpenSerial += 1;
  _imageModalSource = "";
  const modalImage = document.getElementById("modal-image");
  if (modalImage && typeof modalImage.removeAttribute === "function") {
    modalImage.removeAttribute("src");
  }

  if (
    _imageModalPreviouslyFocusedElement &&
    document.contains(_imageModalPreviouslyFocusedElement)
  ) {
    try {
      _imageModalPreviouslyFocusedElement.focus();
    } catch (_e) {

    }
  }
  _imageModalPreviouslyFocusedElement = null;

  return !!modal;
}

function handleModalKeydown(event) {
  if (event.key === "Escape") {
    closeImageModal();
  }
}

// R903: the message an image was opened from was written again (another request, or the same one
// rendered once more), so the large image of the old one goes with it.  An image the user attached is
// not the message's and stays.
function closeImageModalFromPrompt() {
  if (_imageModalSource !== "prompt") return false;
  return closeImageModal();
}

function checkBrowserCompatibility() {
  const features = {
    fileAPI: !!(
      window.File &&
      window.FileReader &&
      window.FileList &&
      window.Blob
    ),
    dragDrop: "ondragstart" in document.createElement("div"),
    canvas: !!document.createElement("canvas").getContext,
    webWorker: !!window.Worker,
    objectURL: !!(window.URL && window.URL.createObjectURL),
    clipboard: !!(navigator.clipboard && navigator.clipboard.read),
  };

  console.debug("Browser compatibility check:", features);

  if (!features.fileAPI) {
    showStatus(t("status.noFileAPI"), "warning");
    return false;
  }

  if (!features.canvas) {
    showStatus(t("status.noCanvas"), "warning");
  }

  return true;
}

function initializeImageFeatures() {

  if (!checkBrowserCompatibility()) {
    console.error("Browser compatibility check failed");
    return;
  }

  try {
    initializeDragAndDrop();
    initializePasteFunction();
    initializeFileSelection();

    const clearBtn = document.getElementById("clear-all-images-btn");
    if (clearBtn && !clearBtn.dataset.aiiaImageUploadWired) {
      clearBtn.dataset.aiiaImageUploadWired = "1";
      clearBtn.addEventListener("click", clearAllImages);
    }

    console.debug("Image features initialized");
  } catch (error) {
    console.error("Image features init failed:", error);
    showStatus(t("status.imageInitFailed"), "error");
  }
}

if (typeof module !== "undefined" && module.exports) {
  module.exports = {
    OBJECT_URL_MAX_AGE_MS,
    OBJECT_URL_CLEANUP_INTERVAL_MS,
    createObjectURL,
    revokeObjectURL,
    cleanupAllObjectURLs,
    cleanupExpiredObjectURLs,
    startPeriodicCleanup,
    stopPeriodicCleanup,
    setupObjectURLCleanupLifecycle,
    _getObjectURLLifecycleState: () => ({
      size: objectURLs.size,
      cleanupIntervalId: objectURLCleanupIntervalId,
      lifecycleListenersInstalled: objectURLLifecycleListenersInstalled,
      trackedUrls: Array.from(objectURLs),
      creationTimes: Array.from(urlCreationTime.entries()),
    }),
  };
}
