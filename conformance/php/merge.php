<?php

// Runs every case in ../cases through vinkla/hashids and hashids/hashids in two lanes (the image's own math
// backend, and the other one forced), then merges the lanes into ../fixtures. conformance/generate.sh
// calls this through `scripts/kit parity regenerate`.

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

$root = dirname(__DIR__);
$fixtures = $root . '/fixtures';
$lanes = $fixtures . '/.lanes';

if (!is_dir("$lanes/auto")) {
    fwrite(STDERR, "no auto lane in $lanes\n");
    exit(1);
}

$installed = json_decode((string) file_get_contents(__DIR__ . '/vendor/composer/installed.json'), true);
$packages = [];
foreach ($installed['packages'] ?? $installed as $package) {
    $packages[$package['name']] = $package['version'];
}
ksort($packages);

$auto = json_decode((string) file_get_contents("$lanes/auto/lane.json"), true, flags: JSON_THROW_ON_ERROR);
$alt = is_file("$lanes/alt/lane.json")
    ? json_decode((string) file_get_contents("$lanes/alt/lane.json"), true, flags: JSON_THROW_ON_ERROR)
    : null;

$encode = static fn (mixed $value): string => json_encode($value, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES
    | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_LINE_TERMINATORS | JSON_INVALID_UTF8_SUBSTITUTE | JSON_THROW_ON_ERROR) . "\n";

$groups = ['construct', 'encode', 'decode', 'hex', 'helpers', 'config', 'factory', 'manager', 'provider', 'facade'];
$cases = 0;
$differences = 0;
if (!is_dir("$fixtures/cases")) {
    mkdir("$fixtures/cases", 0o755, true);
}
// The alt lane forces its backend through subclasses, so an instance reports another class and math class
// there by construction. Those names say which lane ran, not what PHP computed: they are mapped back before
// the lanes are compared.
$probeClasses = [
    'Conformance\\ProbeHashids' => 'Hashids\\Hashids',
    'Conformance\\ProbeFactory' => 'Vinkla\\Hashids\\HashidsFactory',
];
$comparable = static function (array $result) use ($probeClasses): array {
    $map = static function (mixed $value) use (&$map, $probeClasses): mixed {
        if (is_array($value)) {
            foreach ($value as &$item) {
                $item = $map($item);
            }
            unset($item);

            return $value;
        }

        return is_string($value) ? strtr($value, $probeClasses) : $value;
    };
    $result = $map($result);
    if (is_array($result['ok'] ?? null)) {
        unset($result['ok']['class'], $result['ok']['math']);
    }

    return $result;
};

foreach ($groups as $group) {
    $file = "$lanes/auto/cases/$group.json";
    if (!is_file($file)) {
        fwrite(STDERR, "the auto lane didn't write $group.json\n");
        exit(1);
    }
    $autoGroup = json_decode((string) file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);
    $altSteps = [];
    if ($alt !== null) {
        $altGroup = json_decode((string) file_get_contents("$lanes/alt/cases/$group.json"), true, flags: JSON_THROW_ON_ERROR);
        foreach ($altGroup['cases'] as $altCase) {
            foreach ($altCase['steps'] as $index => $step) {
                $altSteps[$altCase['id']][$index] = $step['php'];
            }
        }
    }
    foreach ($autoGroup['cases'] as &$case) {
        $cases++;
        foreach ($case['steps'] as $index => &$step) {
            if (isset($altSteps[$case['id']][$index]) && $comparable($altSteps[$case['id']][$index]) !== $comparable($step['php'])) {
                $step['php_alt'] = $altSteps[$case['id']][$index];
                $differences++;
            }
        }
        unset($step);
    }
    unset($case);
    file_put_contents("$fixtures/cases/$group.json", $encode($autoGroup));
}

$files = [
    'manifest.json' => 'This file.',
    'differences.json' => 'Hand-maintained: where a port deliberately differs from PHP (not generated).',
    'cases/*.json' => 'The cases of conformance/cases with PHP\'s result of each step in "php".',
];
ksort($files);
file_put_contents("$fixtures/manifest.json", $encode([
    'format_version' => 1,
    'generator' => 'conformance/generate.sh',
    'php' => PHP_VERSION,
    'php_int_size' => PHP_INT_SIZE,
    'mb_internal_encoding' => 'UTF-8',
    'bcscale' => 0,
    'locale' => 'C',
    'math_backends' => [
        'normative' => $auto['math'],
        'normative_backend' => $auto['backend'],
        'alternate' => $alt['math'] ?? null,
        'alternate_backend' => $alt['backend'] ?? null,
    ],
    'packages' => $packages,
    'cases' => $cases,
    'backend_differences' => $differences,
    'files' => $files,
]));

exec(sprintf('rm -rf %s', escapeshellarg($lanes)));
echo "wrote $cases cases ($differences steps differ between the math backends)\n";
