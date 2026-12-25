<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Writes crates/hyscribe-phpser/tests/golden/search-replace.tsv: what
// `wp search-replace` does to a stored value, done with PHP's own
// unserialize(), serialize() and json_encode() as the oracle for the Rust
// rewriter. WP-CLI's replacer is str_replace() over the strings of an
// unserialized value (array values and object properties, not keys),
// serialized again; a value that does not unserialize is left as it is.
//
// Usage: php reference/search-replace/golden.php > crates/hyscribe-phpser/tests/golden/search-replace.tsv

ini_set('serialize_precision', '-1');

class Skip extends Exception {}

function json_body(string $text): string {
    return substr(json_encode($text), 1, -1);
}

function looks_serialized(string $s): bool {
    return (bool) preg_match('/^\s*(?:N;|[bid]:[0-9.E+-]+;|[sEaO]:[0-9]+:)/', $s);
}

function leaf(string $s, array $pairs, int $depth, int &$count): string {
    if (!looks_serialized($s)) {
        foreach ($pairs as [$old, $new]) {
            $n = 0;
            $s = str_replace($old, $new, $s, $n);
            $count += $n;
        }
        return $s;
    }
    $value = @unserialize($s);
    if ($depth >= 8 || ($value === false && trim($s) !== 'b:0;')) {
        throw new Skip();
    }
    $before = $count;
    $value = walk($value, $pairs, $depth + 1, $count);
    return $count === $before ? $s : serialize($value);
}

function walk($value, array $pairs, int $depth, int &$count) {
    if (is_string($value)) {
        return leaf($value, $pairs, $depth, $count);
    }
    if (is_array($value)) {
        foreach ($value as $key => $entry) {
            $value[$key] = walk($entry, $pairs, $depth, $count);
        }
    } elseif (is_object($value)) {
        foreach (get_object_vars($value) as $key => $entry) {
            $value->$key = walk($entry, $pairs, $depth, $count);
        }
    }
    return $value;
}

function rewrite(string $stored, string $old, string $new): array {
    $pairs = [[$old, $new]];
    if (json_body($old) !== $old) {
        $pairs[] = [json_body($old), json_body($new)];
    }
    $found = false;
    foreach ($pairs as [$o]) {
        $found = $found || str_contains($stored, $o);
    }
    if (!$found) {
        return ['unchanged', $stored, 0];
    }
    $count = 0;
    try {
        $out = leaf($stored, $pairs, 0, $count);
    } catch (Skip $e) {
        return ['skipped', $stored, 0];
    }
    return $count === 0 ? ['unchanged', $stored, 0] : ['changed', $out, $count];
}

$old = 'http://old.test';
$new = 'https://new.example/blog';
$shared = new stdClass();
$std = (object) ['url' => 'http://old.test/a', 'list' => ['http://old.test/b', 3]];
$cases = [
    'plain text' => 'See http://old.test/page and http://old.test/other',
    'no match' => 'nothing to see',
    'serialized string' => serialize('http://old.test/x'),
    'array' => serialize(['home' => 'http://old.test', 'n' => 7, 'ok' => true, 'f' => 1.5, 'z' => null]),
    'nested array' => serialize(['a' => ['b' => ['c' => 'go to http://old.test/c now']]]),
    'key only' => serialize(['http://old.test' => 'value']),
    'object' => serialize($std),
    'nested serialized' => serialize(['inner' => serialize(['u' => 'http://old.test/in', 'n' => 1]), 'out' => 'http://old.test/o']),
    'nested without match' => serialize(['inner' => serialize(['u' => 'x']), 'out' => 'http://old.test/o']),
    'unicode' => serialize(['t' => "caf\u{e9} http://old.test/\u{1F600}"]),
    'binary' => serialize(['b' => "\0\xff http://old.test \"';{}"]),
    'wrong length' => 'a:1:{s:1:"a";s:20:"http://old.test/xyz";}',
    'truncated' => 'a:2:{s:1:"a";s:16:"http://old.test/x";',
    'json text' => '{"url":"http:\/\/old.test\/a","other":"http://old.test/b"}',
    'json in serialized' => serialize(['json' => '{"u":"http:\/\/old.test\/z"}']),
    'block comment' => "<!-- wp:image {\"url\":\"http://old.test/a.png\"} -->\n<img src=\"http://old.test/a.png\"/>\n<!-- /wp:image -->",
    'object handle' => serialize([$shared, $shared]),
    'empty array' => serialize([]),
    'false' => 'b:0;',
    'null' => 'N;',
    'integer' => 'i:42;',
    'new contains old' => 'x http://old.test y',
    'prefix only' => 'http://old.testing',
];
foreach ($cases as $name => $stored) {
    foreach ([[$old, $new], ['old.test', 'new.example'], ['http://old.test', 'http://old.test/www']] as [$o, $n]) {
        [$status, $out, $count] = rewrite($stored, $o, $n);
        echo implode("\t", [$name, bin2hex($o), bin2hex($n), bin2hex($stored), $status, bin2hex($out), $count]), "\n";
    }
}
// Addresses JSON escapes.
foreach ([['http://old.test', 'https://new.test'], ['caf' . "\u{e9}.test", 'new.test'], ["a\"b\\c/d\t", 'x']] as [$o, $n]) {
    $stored = json_encode(['u' => "$o/p", 'v' => ['w' => "$o"]]) . ' and ' . $o;
    [$status, $out, $count] = rewrite($stored, $o, $n);
    echo implode("\t", ['json escapes', bin2hex($o), bin2hex($n), bin2hex($stored), $status, bin2hex($out), $count]), "\n";
}
