<?php

// Runs the library's cases (construct, encode, decode, hex, helpers) through hashids/hashids itself
// and writes each group's results to the lane's output directory. See conformance/README.md.
//
// This file has no `declare(strict_types=1)`: its calls into the library keep PHP's default coercive
// typing, like the code that calls the library in an application.

namespace Conformance;

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

final class LibraryGenerateTest extends TestCase
{
    public const DEFAULT_ALPHABET = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890';

    /** @var array<string, array<string, string>> */
    private const MATH_CLASSES = ['gmp' => 'Hashids\\Math\\Gmp', 'bcmath' => 'Hashids\\Math\\BCMath'];

    /** @var array<string, list<array<string, mixed>>> */
    private static array $done = [];

    public static function setUpBeforeClass(): void
    {
        self::pinRuntime();
    }

    public static function tearDownAfterClass(): void
    {
        $dir = Lane::outDir() . '/cases';
        if (!is_dir($dir)) {
            mkdir($dir, 0o755, true);
        }
        foreach (Cases::LIBRARY as $group) {
            file_put_contents("$dir/$group.json", Json::text([
                'format_version' => 1,
                'group' => $group,
                'cases' => self::$done[$group] ?? [],
            ]));
        }
    }

    public static function cases(): iterable
    {
        foreach (Cases::load(Cases::LIBRARY) as ['group' => $group, 'case' => $case]) {
            yield "$group/{$case['id']}" => [$group, $case];
        }
    }

    public function test_the_lane_ran_its_math_backend(): void
    {
        $expected = Lane::name() === 'alt' ? Lane::forcedBackend() : Lane::automaticBackend();
        self::assertNotNull(self::MATH_CLASSES[$expected] ?? null, "no math backend: '$expected'");
        self::assertSame(self::MATH_CLASSES[$expected], Inspect::hashids(Lane::hashids())['math']);
    }

    #[DataProvider('cases')]
    public function test_case(string $group, array $case): void
    {
        bcscale((int) ($case['bcscale'] ?? 0));
        try {
            $values = new Steps(null);
            $setup = $case['setup'] ?? [];
            $hashids = Lane::hashids(
                Json::unwrap($setup['salt'] ?? '', $values),
                Json::unwrap($setup['min_hash_length'] ?? 0, $values),
                Json::unwrap($setup['alphabet'] ?? self::DEFAULT_ALPHABET, $values),
            );
            $steps = (new Runner())->run($case, $hashids);
        } finally {
            bcscale(0);
        }
        self::$done[$group][] = array_merge($case, ['steps' => $steps]);
        $this->addToAssertionCount(1);
    }

    /** The settings PHP's output could depend on. */
    private static function pinRuntime(): void
    {
        mb_internal_encoding('UTF-8');
        setlocale(LC_ALL, 'C');
        bcscale(0);
        date_default_timezone_set('UTC');
    }
}
