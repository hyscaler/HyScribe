<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by exif-golden.sh inside the PHP container: what
// wp_read_image_metadata() makes of the small corpus JPEG ($argv[1]) with
// an EXIF block of each case. Nothing is written to the database. Prints,
// tab separated:
//   exif <case> <APP1 payload after "Exif\0\0" in hex> <tail in hex> <result>
// The file is the JPEG's SOI, an APP1 of the payload, the rest of the JPEG
// with the tail (made of whole segments) put before its first scan, and
// the result is the serialized metadata in hex, or `error` where PHP
// stopped (WordPress's TypeError of trim() over several values).

[, $small] = $argv;
define('WP_USE_THEMES', false);
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/image.php';
error_reporting(0);
set_error_handler(fn() => true);

function ent(int $tag, int $type, int $count, string $bytes, ?string $ptr = null): array {
	return [$tag, $type, $count, $bytes, $ptr];
}
function ptr(int $tag, string $to): array {
	return ent($tag, 4, 1, '', $to);
}
function asc(int $tag, string $text): array {
	return ent($tag, 2, strlen($text) + 1, $text . "\0");
}
function shorts(int $tag, int ...$values): array {
	return ent($tag, 3, count($values), pack('n*', ...$values));
}
function rat(int $tag, int $num, int $den): array {
	return ent($tag, 5, 1, pack('NN', $num, $den));
}
function comment(string $code, string $text): array {
	return ent(0x9286, 7, strlen($code . $text), $code . $text);
}
// Directories by name, the first IFD0; $next names the directory each
// one's next-IFD pointer leads to; a `ptr` entry holds the offset of the
// directory it names, a number as itself.
function tiff(array $ifds, bool $little = false, array $next = [], ?int $first = null): string {
	$p16 = fn($n) => pack($little ? 'v' : 'n', $n);
	$p32 = fn($n) => pack($little ? 'V' : 'N', $n);
	$at = [];
	$pos = 8;
	foreach ($ifds as $name => $entries) {
		$at[$name] = $pos;
		$pos += 2 + 12 * count($entries) + 4;
		foreach ($entries as $e) {
			if ($e[4] === null && strlen($e[3]) > 4) {
				$pos += strlen($e[3]);
			}
		}
	}
	$out = ($little ? 'II' : 'MM') . $p16(42) . $p32($first ?? 8);
	foreach ($ifds as $name => $entries) {
		$data_at = $at[$name] + 2 + 12 * count($entries) + 4;
		$head = $p16(count($entries));
		$data = '';
		foreach ($entries as [$tag, $type, $count, $bytes, $to]) {
			$head .= $p16($tag) . $p16($type) . $p32($count);
			if ($to !== null) {
				$head .= $p32($at[$to] ?? (int) $to);
			} elseif (strlen($bytes) <= 4) {
				$head .= str_pad($bytes, 4, "\0");
			} else {
				$head .= $p32($data_at + strlen($data));
				$data .= $bytes;
			}
		}
		$head .= $p32(isset($next[$name]) ? ($at[$next[$name]] ?? (int) $next[$name]) : 0);
		$out .= $head . $data;
	}
	return $out;
}
function main(array $entries, bool $little = false): string {
	return tiff(['m' => $entries], $little);
}
function app1(string $tiff): string {
	return "\xFF\xE1" . pack('n', strlen($tiff) + 8) . "Exif\0\0" . $tiff;
}

$cases = [];
$add = function (string $name, string $tiff, string $tail = '') use (&$cases) {
	$cases[] = [$name, $tiff, $tail];
};
$both = function (string $name, callable $make) use ($add) {
	$add("$name-mm", $make(false));
	$add("$name-ii", $make(true));
};

// Each field and the types it may have.
$both('text-fields', fn($l) => main([asc(0x010E, 'A description'), asc(0x013B, ' Artist '), asc(0x8298, 'Copyright'), asc(0x0110, 'Model X'), asc(0x9004, '2024:05:06 07:08:09')], $l));
$both('numbers', fn($l) => main([rat(0x829D, 28, 10), rat(0x920A, 355, 10), rat(0x829A, 1, 250), shorts(0x8827, 400), shorts(0x0112, 6)], $l));
$add('fnumber-rounding', main([rat(0x829D, 201, 200)]));
$add('fnumber-zero-denominator', main([rat(0x829D, 5, 0)]));
$add('fnumber-zero', main([rat(0x829D, 0, 1)]));
$add('fnumber-short', main([shorts(0x829D, 4)]));
$add('fnumber-signed', main([ent(0x829D, 10, 1, pack('NN', 0xFFFFFFFB, 2))]));
$add('fnumber-byte', main([ent(0x829D, 1, 1, "\x05")]));
$add('fnumber-ascii-fraction', main([ent(0x829D, 2, 4, "7/2\0")]));
$add('fnumber-ascii-number', main([ent(0x829D, 2, 4, "2.8\0")]));
$add('fnumber-ascii-bad', main([ent(0x829D, 2, 4, "f/2\0")]));
$add('fnumber-two', main([ent(0x829D, 5, 2, pack('NNNN', 1, 2, 3, 4))]));
$add('fnumber-double', main([ent(0x829D, 12, 1, pack('e', 2.8))]));
$add('fnumber-float', main([ent(0x829D, 11, 1, pack('g', 5.6))]));
$add('focal-short', main([shorts(0x920A, 50)]));
$add('focal-two', main([ent(0x920A, 5, 2, pack('NNNN', 1, 2, 3, 4))]));
$add('focal-long', main([ent(0x920A, 4, 1, pack('N', 85))]));
$add('focal-slong-negative', main([ent(0x920A, 9, 1, pack('N', 0xFFFFFFFF))]));
$add('focal-zero', main([rat(0x920A, 0, 1)]));
$add('exposure-fraction', main([rat(0x829A, 1, 4000)]));
$add('exposure-long', main([ent(0x829A, 4, 1, pack('N', 30))]));
$add('exposure-two', main([ent(0x829A, 5, 2, pack('NNNN', 1, 2, 3, 4))]));
$add('iso-two', main([shorts(0x8827, 100, 200)]));
$add('iso-zero', main([shorts(0x8827, 0)]));
$add('iso-long', main([ent(0x8827, 4, 1, pack('N', 6400))]));
$add('iso-ascii', main([ent(0x8827, 2, 4, "800\0")]));
$add('orientation-ascii', main([ent(0x0112, 2, 2, "6\0")]));
$add('orientation-zero', main([shorts(0x0112, 0)]));
$add('orientation-long', main([ent(0x0112, 4, 1, pack('N', 8))]));
$add('orientation-two', main([shorts(0x0112, 6, 1)]));
$add('orientation-byte', main([ent(0x0112, 1, 1, "\x03")]));
$add('orientation-text', main([ent(0x0112, 2, 8, "<b>6</b>\0")]));
foreach (['0x010E' => 'description', '0x013B' => 'artist', '0x8298' => 'copyright', '0x0110' => 'model', '0x9004' => 'digitized'] as $tag => $label) {
	$tag = hexdec($tag);
	$add("two-shorts-$label", main([shorts($tag, 1, 2)]));
	$add("one-short-$label", main([shorts($tag, 5)]));
	$add("two-ascii-$label", main([ent($tag, 2, 4, "a\0b\0")]));
	$add("empty-$label", main([ent($tag, 2, 1, "\0")]));
	$add("count-zero-$label", main([ent($tag, 2, 0, '')]));
}

// Title and caption from the description, the comment and the Windows comment.
$long = str_repeat('d', 90);
$add('title-long-description', main([asc(0x010E, $long)]));
$add('description-and-comment', main([asc(0x010E, 'Title'), comment("ASCII\0\0\0", 'The comment')]));
$add('description-equals-comment', main([asc(0x010E, 'Same'), comment("ASCII\0\0\0", 'Same')]));
$add('long-description-and-comment', main([asc(0x010E, $long), comment("ASCII\0\0\0", 'The comment')]));
$add('comment-only', main([comment("ASCII\0\0\0", 'Only a comment')]));
$add('comment-only-long', main([comment("ASCII\0\0\0", str_repeat('c', 90))]));
$add('comment-bare-code', main([comment("ASCII", '')]));
$add('comment-bare-unicode', main([ent(0x9286, 7, 7, 'UNICODE')]));
$add('comment-bare-jis', main([ent(0x9286, 7, 3, 'JIS')]));
$add('comment-code-only', main([ent(0x9286, 7, 8, "ASCII\0\0\0")]));
$add('comment-zero-count', main([ent(0x9286, 7, 0, '')]));
$add('description-bare-code', main([asc(0x010E, 'ASCII')]));
$add('comment-zero-code', main([comment("\0\0\0\0\0\0\0\0", 'Zero code')]));
$add('comment-zero-code-nul-first', main([comment("\0\0\0\0\0\0\0\0", "\0Zero")]));
$add('comment-lowercase-code', main([comment("ascii\0\0\0", 'Lower')]));
$add('comment-unknown-code', main([comment('UNKNOWN!', 'text')]));
$add('comment-short', main([ent(0x9286, 7, 4, 'abcd')]));
$add('comment-nul-inside', main([comment("ASCII\0\0\0", "ab\0cd")]));
$add('comment-padded', main([comment("ASCII\0\0\0", "  padded \0\0 ")]));
$add('comment-in-ascii-format', main([ent(0x9286, 2, 14, "ASCII\0\0\0string\0")]));
$add('comment-in-byte-format', main([ent(0x9286, 1, 10, "ASCII\0\0\0hi")]));
$add('comment-in-short-format', main([ent(0x9286, 3, 5, "ASCII\0\0\0hi")]));
$add('comment-in-long-format', main([ent(0x9286, 4, 3, "ASCII\0\0\0hi\0\0")]));
$add('comment-in-rational-format', main([ent(0x9286, 5, 2, "ASCII\0\0\0hi\0\0\0\0\0\0")]));
$add('comment-in-double-format', main([ent(0x9286, 12, 2, "ASCII\0\0\0hi\0\0\0\0\0\0")]));
$both('comment-unicode', fn($l) => main([comment("UNICODE\0", $l ? "H\0i\0" : "\0H\0i")], $l));
$add('comment-unicode-bom-be', main([comment("UNICODE\0", "\xFE\xFF\0H\0i")], true));
$add('comment-unicode-bom-le', main([comment("UNICODE\0", "\xFF\xFEH\0i\0")]));
$add('comment-unicode-bom-only', main([comment("UNICODE\0", "\xFF\xFE")]));
$add('comment-unicode-odd', main([comment("UNICODE\0", "\0H\0")]));
$add('comment-unicode-one-byte', main([comment("UNICODE\0", 'H')]));
$add('comment-unicode-bom-odd', main([comment("UNICODE\0", "\xFE\xFF\0")]));
$add('comment-unicode-surrogate', main([comment("UNICODE\0", "\xD8\0\0A")]));
$add('comment-unicode-euro', main([comment("UNICODE\0", "\x20\xACA\0")]));
$add('comment-unicode-latin9', main([comment("UNICODE\0", "\x01\x60\x01\x61\x01\x7D\x01\x7E\x01\x52\x01\x53\x01\x78\x00\xA4\x00\xE9")]));
$add('comment-unicode-cjk', main([comment("UNICODE\0", "\x4E\x2D\x65\x87")]));
$add('comment-unicode-nul-inside', main([comment("UNICODE\0", "\0A\0\0\0B")]));
$add('comment-unicode-nul-end', main([comment("UNICODE\0", "\0A\0B\0\0")]));
$add('comment-jis', main([comment("JIS\0\0\0\0\0", 'Hello')]));
$add('comment-jis-empty', main([comment("JIS\0\0\0\0\0", '')]));
$add('comment-jis-nul-inside', main([comment("JIS\0\0\0\0\0", "a\0b")]));
$add('comment-utf8', main([comment("ASCII\0\0\0", "Caf\xC3\xA9")]));
$add('comment-latin1', main([comment("ASCII\0\0\0", "Caf\xE9")]));
$add('comment-markup', main([comment("ASCII\0\0\0", '<b>bold</b> <script>x</script>')]));

// Windows XP comment and author, in UCS-2 of the block's byte order.
$ucs = fn(string $s, bool $l) => implode('', array_map(fn($c) => $l ? pack('v', ord($c)) : pack('n', ord($c)), str_split($s)));
$both('xp-comment', fn($l) => main([ent(0x9C9C, 1, 12, $ucs('Windows', $l) . "\0\0")], $l));
$both('xp-author', fn($l) => main([ent(0x9C9D, 1, 8, $ucs('Ann', $l) . "\0\0")], $l));
$add('xp-both', main([ent(0x9C9C, 1, 8, $ucs('Note', false)), ent(0x9C9D, 1, 6, $ucs('Bob', false))]));
$add('xp-author-after-artist', main([ent(0x9C9D, 1, 6, $ucs('Bob', false)), asc(0x013B, 'Artist')]));
$add('xp-comment-with-comment', main([comment("ASCII\0\0\0", 'User'), ent(0x9C9C, 1, 8, $ucs('Note', false))]));
$add('xp-comment-with-description', main([asc(0x010E, 'Desc'), ent(0x9C9C, 1, 8, $ucs('Note', false))]));
$add('xp-odd', main([ent(0x9C9C, 1, 5, "\0A\0B\0")]));
$add('xp-bom', main([ent(0x9C9C, 1, 6, "\xFE\xFF\0A\0B")]));
$add('xp-bom-le', main([ent(0x9C9C, 1, 6, "\xFF\xFEA\0B\0")], true));
$add('xp-euro', main([ent(0x9C9C, 1, 4, "\x20\xAC\0A")]));
$add('xp-unmappable', main([ent(0x9C9C, 1, 4, "\x4E\x2D\0A")]));
$add('xp-nul-first', main([ent(0x9C9C, 1, 4, "\0\0\0A")]));
$add('xp-nul-inside', main([ent(0x9C9C, 1, 8, "\0A\0\0\0B\0C")]));
$add('xp-empty', main([ent(0x9C9C, 1, 0, '')]));
$add('xp-ascii-format', main([ent(0x9C9C, 2, 4, "\0A\0\0")]));
$add('xp-short-format', main([ent(0x9C9C, 3, 2, "\0A\0B")]));
$add('xp-long', main([ent(0x9C9C, 1, 26, $ucs('A long Windows comment', false))]));
$add('xp-author-in-gps', tiff(['m' => [ptr(0x8825, 'g')], 'g' => [ent(0x9C9D, 1, 4, "\0A\0B")]]));

// Precedence of the main and the EXIF directory.
$add('exif-over-main', tiff(['m' => [asc(0x0110, 'Main'), ptr(0x8769, 'e'), asc(0x013B, 'MainArtist')], 'e' => [asc(0x0110, 'Exif')]]));
$add('exif-empty-over-main', tiff(['m' => [asc(0x0110, 'Main'), ptr(0x8769, 'e')], 'e' => [ent(0x0110, 2, 1, "\0")]]));
$add('last-of-a-tag', main([asc(0x0110, 'First'), asc(0x0110, 'Second')]));
$add('last-empty-of-a-tag', main([asc(0x0110, 'First'), ent(0x0110, 2, 1, "\0")]));
$add('comment-main-then-exif', tiff(['m' => [comment("ASCII\0\0\0", 'Main'), ptr(0x8769, 'e')], 'e' => [comment("ASCII\0\0\0", 'Exif')]]));
$add('comment-exif-then-main', tiff(['m' => [ptr(0x8769, 'e'), comment("ASCII\0\0\0", 'Main')], 'e' => [comment("ASCII\0\0\0", 'Exif')]]));
$add('comment-then-empty-comment', main([comment("ASCII\0\0\0", 'First'), ent(0x9286, 7, 0, '')]));
$add('comment-then-code-only', main([comment("ASCII\0\0\0", 'First'), ent(0x9286, 7, 8, "ASCII\0\0\0")]));
$add('numbers-in-exif', tiff(['m' => [ptr(0x8769, 'e')], 'e' => [rat(0x829D, 28, 10), rat(0x920A, 50, 1), rat(0x829A, 1, 60), shorts(0x8827, 200), asc(0x9004, '2024:05:06 07:08:09')]]));
$add('fields-in-gps-are-not-read', tiff(['m' => [ptr(0x8825, 'g')], 'g' => [asc(0x0110, 'Gps'), asc(0x013B, 'Gps')]]));
$add('fields-in-interop-are-not-read', tiff(['m' => [ptr(0x8769, 'e')], 'e' => [ptr(0xA005, 'i')], 'i' => [asc(0x0110, 'Interop')]]));
$add('fields-in-thumbnail-are-not-read', tiff(['m' => [asc(0x0110, 'Main')], 't' => [asc(0x013B, 'Thumb'), asc(0x0110, 'Thumb')]], false, ['m' => 't']));
$add('pointers-in-thumbnail-are-not-followed', tiff(['m' => [asc(0x0110, 'Main')], 't' => [ptr(0x8769, 'e')], 'e' => [asc(0x013B, 'Exif')]], false, ['m' => 't']));
$add('next-of-exif-is-not-followed', tiff(['m' => [ptr(0x8769, 'e')], 'e' => [asc(0x0110, 'Exif')], 't' => [asc(0x013B, 'Next')]], false, ['e' => 't']));
$add('interop-next-followed', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'Main')], 'e' => [ptr(0xA005, 'i')], 'i' => [], 't' => [asc(0x013B, 'T')]], false, ['i' => 't']));
$add('interop-next-bad-aborts', tiff(['m' => [ptr(0x8769, 'e')], 'e' => [ptr(0xA005, 'i'), asc(0x0110, 'After')], 'i' => []], false, ['i' => '9999']));
$add('main-next-pointer-bad', substr(main([asc(0x0110, 'Main')]), 0, 8 + 2 + 12) . pack('N', 0x7FFFFFFF) . substr(main([asc(0x0110, 'Main')]), 8 + 2 + 12 + 4));

// Damaged blocks: what was read before the damage counts.
$ok = asc(0x010E, 'Before');
$add('pointer-beyond-block', main([$ok, ent(0x8769, 4, 1, pack('N', 0xFFFF)), asc(0x0110, 'After')]));
$add('pointer-count-zero', main([$ok, ent(0x8769, 4, 0, ''), asc(0x0110, 'After')]));
$add('pointer-into-header', main([$ok, ent(0x8769, 4, 1, pack('N', 0)), asc(0x0110, 'After')]));
$add('pointer-to-itself', tiff(['m' => [$ok, ptr(0x8769, 'm'), asc(0x0110, 'After')]]));
$add('pointer-type-short', main([$ok, ent(0x8769, 3, 1, pack('n', 8) . "\0\0"), asc(0x0110, 'After')]));
$add('gps-pointer-bad', main([$ok, ent(0x8825, 4, 1, pack('N', 0xFFFF)), asc(0x0110, 'After')]));
$add('interop-pointer-bad', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [$ok, ent(0xA005, 4, 1, pack('N', 0xFFFF))]]));
$add('sub-directory-too-short', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [$ok, ent(0x8827, 3, 1, "\0\x64")]]) . '');
$add('entry-count-too-big', substr(main([$ok]), 0, 8) . pack('n', 500) . substr(main([$ok]), 10));
$add('entry-count-fits-no-next', substr(main([$ok, asc(0x0110, 'Second')]), 0, 8 + 2 + 24));
$add('entry-count-fits-next-cut', substr(main([$ok, asc(0x0110, 'Second')]), 0, 8 + 2 + 24 + 2));
$add('first-offset-below-8', tiff(['m' => [$ok]], false, [], 4));
$add('first-offset-8', tiff(['m' => [$ok]], false, [], 8));
$add('first-offset-at-end', tiff(['m' => [$ok]], false, [], strlen(main([$ok]))));
$add('first-offset-beyond', tiff(['m' => [$ok]], false, [], 0x10000));
$add('value-offset-beyond-file', main([$ok, ent(0x0110, 2, 5000, 'x')]));
$add('value-offset-into-file', main([$ok, ent(0x0110, 2, 40, pack('N', 0))]));
$add('byte-count-huge', main([$ok, ent(0x0110, 4, 0x20000000, pack('N', 100)), asc(0x013B, 'After')]));
$add('byte-count-2gb', main([$ok, ent(0x0110, 1, 0x80000000, pack('N', 100)), asc(0x013B, 'After')]));
$add('format-zero', main([$ok, ent(0x0110, 0, 3, 'abc'), asc(0x013B, 'After')]));
$add('format-14', main([$ok, ent(0x0110, 14, 3, 'abc'), asc(0x013B, 'After')]));
$add('format-13', main([$ok, ent(0x0110, 13, 3, 'abc'), asc(0x013B, 'After')]));
$add('format-65535', main([$ok, ent(0x0110, 0xFFFF, 3, 'abc'), asc(0x013B, 'After')]));
foreach ([0x829D, 0x9201, 0x9202, 0x9205, 0x9206, 0xA002, 0xA20E, 0xA210] as $tag) {
	$add(sprintf('count-zero-%04x', $tag), main([$ok, ent($tag, 5, 0, ''), asc(0x0110, 'After')]));
	$add(sprintf('count-zero-%04x-in-exif', $tag), tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [$ok, ent($tag, 5, 0, '')]]));
	$add(sprintf('count-zero-%04x-in-gps', $tag), tiff(['m' => [ptr(0x8825, 'g'), asc(0x0110, 'After')], 'g' => [$ok, ent($tag, 5, 0, '')]]));
}
$add('count-zero-other-tag', main([$ok, ent(0x0110, 2, 0, ''), asc(0x013B, 'After')]));
$add('count-zero-iso', main([$ok, ent(0x8827, 3, 0, ''), asc(0x013B, 'After')]));
$add('makernote-garbage', tiff(['m' => [ptr(0x8769, 'e')], 'e' => [$ok, ent(0x927C, 7, 20, str_repeat("\x01", 20)), asc(0x0110, 'After')]]));
$add('count-cut-in-entry', substr(main([$ok, asc(0x0110, 'Second')]), 0, 8 + 2 + 12 + 5));
// Nesting: the main directory and the EXIF directories inside each other.
foreach ([8, 9, 10, 11, 12] as $depth) {
	$ifds = [];
	for ($i = 0; $i <= $depth; $i++) {
		$ifds["d$i"] = $i < $depth ? [asc(0x0110, "Level $i"), ptr(0x8769, 'd' . ($i + 1))] : [asc(0x0110, "Level $i")];
	}
	$add("nested-$depth", tiff($ifds));
}
$add('nested-with-artist-after', tiff(['m' => [ptr(0x8769, 'e'), asc(0x013B, 'After')], 'e' => [ptr(0x8769, 'f')], 'f' => [asc(0x0110, 'Deep')]]));

// A second EXIF segment, and a scan the segments cannot give.
$second = app1(main([asc(0x0110, 'Second')]));
$add('second-block-ignored', main([$ok]), $second);
$add('second-block-after-bad-header', "XX\0*\0\0\0\x08" . "\0\0\0\0\0\0", $second);
$add('second-block-after-offset-below-8', tiff(['m' => [$ok]], false, [], 4), $second);
$add('second-block-after-offset-beyond', tiff(['m' => [$ok]], false, [], 0x10000), $second);
$add('second-block-after-short-header', 'MM', $second);
$add('second-block-after-bad-magic', "MM\0+\0\0\0\x08\0\0\0\0\0\0", $second);
$add('second-block-after-offset-at-end-bad', substr(main([$ok]), 0, 8 + 1), $second);
$add('scan-length-beyond-file', main([$ok]), "\xFF\xE2\xFF\xFF");
$add('scan-length-short', main([$ok]), "\xFF\xE2\x00\x01");
$add('scan-length-zero', main([$ok]), "\xFF\xE2\x00\x00");
$add('scan-marker-without-length', main([$ok]), "\xFF\xE2\x00");
$add('scan-padding', main([$ok]), "\xFF\xFF\xFF\xFF\xE2\x00\x04ab");
$add('scan-comment', main([$ok]), "\xFF\xFE\x00\x06abcd");
$add('scan-comment-then-junk', main([$ok]), "\xFF\xFE\x00\x06abcdxy\xFF\xE2\x00\x04ab");
$add('scan-restart-marker', main([$ok]), "\xFF\xD0\x00\x04ab");
$add('scan-end-of-image', main([$ok]), "\xFF\xD9\x00\x04ab");
$add('scan-no-marker-prefix', main([$ok]), "\x00\x00\x04ab");
$add('scan-second-block-after-others', main([$ok]), "\xFF\xE2\x00\x04ab" . $second);
$add('scan-bad-after-second-block', main([$ok]), $second . "\xFF\xE2\xFF\xFF");
$add('scan-non-exif-app1', main([$ok]), "\xFF\xE1\x00\x0AXMPxxxxx");
$add('scan-short-app1', main([$ok]), "\xFF\xE1\x00\x08Exif\0\0");
$add('scan-lowercase-exif', main([$ok]), "\xFF\xE1\x00\x10exif\0\0MM\0*\0\0\0\x08");

// More of the scan: segment lengths, strays after a comment, markers at the end.
$com = "\xFF\xFE\x00\x04ab";
$ok2 = "\xFF\xE2\x00\x04ab";
$add('scan-length-two', main([$ok]), "\xFF\xE2\x00\x02");
$add('scan-length-one-then-segment', main([$ok]), "\xFF\xE2\x00\x01\x00\x04ab");
$add('scan-eoi-length-beyond', main([$ok]), "\xFF\xD9\xFF\xFF");
$add('scan-comment-stray-one', main([$ok]), $com . 'x' . $ok2);
$add('scan-comment-stray-two', main([$ok]), $com . 'xy' . $ok2);
$add('scan-comment-stray-three', main([$ok]), $com . 'xyz' . $ok2);
$add('scan-comment-nul-strays', main([$ok]), $com . "\0\0" . $ok2);
$add('scan-comment-stray-before-padding', main([$ok]), $com . "x\xFF" . $ok2);
$add('scan-comment-no-stray-then-stray', main([$ok]), $com . $com . 'xy' . $ok2);
$add('scan-comment-stray-twice', main([$ok]), $com . 'xy' . $com . 'xy' . $ok2);
$add('scan-comment-clean-then-stray', main([$ok]), $com . $ok2 . $com . 'xy' . $ok2);
$add('scan-stray-without-comment', main([$ok]), 'xy' . $ok2);
// The EXIF header's bounds: where a second segment is taken.
$add('second-block-after-8-byte-header', "MM\0*\0\0\0\x08", $second);
$add('second-block-after-offset-at-end', tiff(['m' => [$ok]], false, [], strlen(main([$ok]))), $second);
$add('second-block-after-offset-one-past', tiff(['m' => [$ok]], false, [], strlen(main([$ok])) + 1), $second);
$add('second-block-after-offset-7', tiff(['m' => [$ok]], false, [], 7), $second);
// Directories with no room for their next pointer, and next pointers of each kind.
$add('sub-directory-no-next-room', substr(tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [ent(0x013B, 2, 4, "Art\0")]]), 0, -4));
$add('interop-no-next-room', substr(tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [ptr(0xA005, 'i')], 'i' => [ent(0x013B, 2, 4, "Art\0")]]), 0, -4));
$add('thumbnail-no-next-room', substr(tiff(['m' => [asc(0x0110, 'Main')], 't' => [ent(0x013B, 2, 4, "Art\0")]], false, ['m' => 't']), 0, -4));
$add('sub-directory-next-room', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [ent(0x013B, 2, 4, "Art\0")]]));
$bad = ent(0x829D, 5, 0, '');
$add('interop-next-8', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'Mid'), $bad], 'e' => [ptr(0xA005, 'i')], 'i' => []], false, ['i' => 8]));
$add('interop-next-zero', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [ptr(0xA005, 'i')], 'i' => []]));
$add('interop-next-7', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'Mid'), $bad], 'e' => [ptr(0xA005, 'i')], 'i' => []], false, ['i' => 7]));
$add('exif-next-bad-not-followed', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [asc(0x013B, 'Exif')], 't' => [$bad]], false, ['e' => 't']));
$add('interop-next-bad-entry', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [ptr(0xA005, 'i')], 'i' => [], 't' => [$bad]], false, ['i' => 't']));
$add('interop-next-beyond', tiff(['m' => [ptr(0x8769, 'e'), asc(0x0110, 'After')], 'e' => [ptr(0xA005, 'i')], 'i' => []], false, ['i' => 9999]));
$add('gps-next-beyond', tiff(['m' => [ptr(0x8825, 'g'), asc(0x0110, 'After')], 'g' => []], false, ['g' => 9999]));
$add('gps-next-bad-entry', tiff(['m' => [ptr(0x8825, 'g'), asc(0x0110, 'After')], 'g' => [], 't' => [$bad]], false, ['g' => 't']));
$add('main-next-beyond', tiff(['m' => [asc(0x0110, 'Main')]], false, ['m' => 9999]));
$add('main-next-bad-entry', tiff(['m' => [asc(0x0110, 'Main')], 't' => [$bad]], false, ['m' => 't']));
foreach ([8, 9, 10] as $levels) {
	$ifds = ['m' => [ptr(0x8769, 'e1'), asc(0x0110, 'After')]];
	for ($i = 1; $i < $levels; $i++) {
		$ifds["e$i"] = [ptr(0x8769, 'e' . ($i + 1))];
	}
	$ifds["e$levels"] = [ptr(0xA005, 'i')];
	$ifds['i'] = [];
	$ifds['t'] = [];
	$add("interop-thumb-after-$levels-levels", tiff($ifds, false, ['i' => 't']));
}
// Values of other types.
$add('orientation-sshort', main([ent(0x0112, 8, 1, pack('n', 0xFFFF))]));
$add('orientation-float', main([ent(0x0112, 11, 1, pack('g', 6.0))]));
$add('orientation-double', main([ent(0x0112, 12, 1, pack('e', 6.0))]));
$add('orientation-float-fraction', main([ent(0x0112, 11, 1, pack('g', 2.5))]));
$add('orientation-sshort-two', main([ent(0x0112, 8, 2, pack('n*', 6, 0xFFFF))]));
$add('iso-sshort', main([ent(0x8827, 8, 1, pack('n', 0xFFFE))]));
$add('iso-float', main([ent(0x8827, 11, 1, pack('g', 100.0))]));
// A value that ends at the end of the file, and one byte past it.
$small_len = strlen(file_get_contents($small));
foreach ([0, 1] as $past) {
	$value = fn(int $offset) => main([asc(0x013B, 'Before'), ent(0x0110, 2, 6, '', (string) $offset)]);
	$tiff_len = strlen($value(0));
	$offset = $small_len + 10 + $tiff_len - 12 - 6 + $past;
	$add("value-at-file-end-$past", $value($offset));
}

// Dates as DateTimeDigitized.
foreach (['2024:05:06 07:08:09', '2024:05:06 7:8', '2024:05:06 07:08', '2024:05:06', '2024:05:06 ', '0000:00:00 00:00:00', '0000:00:00', '    :  :     :  :  ', ':: ::', '2024:00:00 00:00:00', '2024:00:31', '2024:12:00', '2024:02:30', '2023:02:29', '2024:04:31', '2024:13:01', '2024:05:32', '2024:05:40', '2024:12:31 23:59:60', '2024:12:31 23:59:61', '2024:05:06 24:00:00', '2024:05:06 24:30:00', '2024:05:06 24:00:01', '2024:05:06 25:00:00', '2024:05:06 07:60:00', '2024:05:06 07', '2024:05:06 7', '2024:05:06 07::09', '2024:05:06 :08:09', '2024:05:06 07:08:', '2024:05:06 007:08:09', '2024:05:06 07:008:09', '2024:05:06 07:08:09:10', '2024:05:06 07:08:09.5', '2024:05:06 0715', '2024:05:06 am', '2024:05:06 07:08:09 +0200', '2024:05:06  07:08:09', ' 2024:05:06 07:08:09 ', '2024:5:6 7:8:9', '2024:005:06', '99:05:06 07:08:09', '70:01:01 00:00:00', '69:01:01 00:00:00', '0:05:06', '00:05:06', '5:05:06', '000:05:06', '024:05:06', '999:05:06', '20245:05:06', '1969:12:31 23:59:59', '1970:01:01 00:00:00', '2038:01:19 03:14:08', '9999:12:31 23:59:59', '2024-05-06 07:08:09', '2024:05', '2024', '2024::', '2024::06', ':05:06', '::06', '2024:05:', 'garbage', 'tomorrow', '2024:05:06T07:08:09', '0001:00:00', '0001:01:01 00:00:00', '1:1:1 1:1:1'] as $i => $date) {
	$add("date-$i", main([asc(0x9004, $date)]));
}
// Shapes cameras write: no text, unset dates, padding, a missing end, dashes.
foreach (['', '2024:05:06 07:08:09  ', '2024:05:06 07:08:09 x', "2024:05:06 07:08:09\0 x", "\0 2024:05:06 07:08:09", '2024-05-06', '2024-05-06 07:08', '2024-05-06 07:08:09 ', '2024-05-06  07:08:09', '2024/05/06 07:08:09', '2024-05-06T07:08:09', '0000-00-00 00:00:00', '2024-5-6 7:8:9', '2024.05.06 07:08:09', '06/05/2024 07:08:09'] as $i => $date) {
	$add("date-shape-$i", main([asc(0x9004, $date)]));
}
foreach ([19 => '2024:05:06 07:08:09', 20 => '2024:05:06 07:08:09 ', 21 => "2024:05:06 07:08:09\0\0", 22 => "                      "] as $count => $bytes) {
	$add("date-count-$count", main([ent(0x9004, 2, $count, $bytes)]));
}
$add('date-all-nul', main([ent(0x9004, 2, 20, str_repeat("\0", 20))]));
$add('date-short-format', main([shorts(0x9004, 2024)]));
$add('date-zero-string', main([asc(0x9004, '0')]));

$small_bytes = file_get_contents($small);
$scan = strpos($small_bytes, "\xFF\xDA");
$dir = sys_get_temp_dir() . '/hs-exif';
@mkdir($dir);
foreach ($cases as [$name, $tiff, $tail]) {
	$file = "$dir/$name.jpg";
	$jpeg = substr($small_bytes, 0, 2) . app1($tiff) . substr($small_bytes, 2, $scan - 2) . $tail . substr($small_bytes, $scan);
	file_put_contents($file, $jpeg);
	try {
		$result = bin2hex(serialize(wp_read_image_metadata($file)));
	} catch (Throwable $e) {
		$result = 'error';
	}
	echo "exif\t$name\t", bin2hex($tiff), "\t", bin2hex($tail), "\t$result\n";
	unlink($file);
}
rmdir($dir);
