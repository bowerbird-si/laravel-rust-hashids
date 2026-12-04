<?php

// Writes <HASHIDS_OUT>/lane.json: the lane this process runs and the math backend it really used.

require __DIR__ . '/vendor/autoload.php';

$lane = getenv('HASHIDS_LANE') ?: 'auto';
$forced = getenv('HASHIDS_FORCE_MATH') ?: '';
$out = getenv('HASHIDS_OUT') ?: '';
if ($out === '') {
    fwrite(STDERR, "HASHIDS_OUT must name the directory the lane writes to\n");
    exit(1);
}
if (!is_dir($out)) {
    mkdir($out, 0o755, true);
}
$backend = $lane === 'alt' ? $forced : (Conformance\Lane::automaticBackend() ?: 'none');
$math = Conformance\Inspect::hashids(Conformance\Lane::hashids())['math'];
$expected = ['gmp' => 'Hashids\\Math\\Gmp', 'bcmath' => 'Hashids\\Math\\BCMath'];
if (($expected[$backend] ?? null) !== $math) {
    fwrite(STDERR, "the $lane lane expected $backend but ran $math\n");
    exit(1);
}

file_put_contents(rtrim($out, '/') . '/lane.json', json_encode(
    ['lane' => $lane, 'backend' => $backend, 'math' => $math],
    JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR,
) . "\n");
echo "lane $lane: $backend\n";
