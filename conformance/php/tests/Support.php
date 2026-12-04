<?php

// The shared machinery of the fixture generator: the lane, the probes and the step runner.
// This file has no `declare(strict_types=1)`, so calls into the library keep PHP's default
// coercive typing, like the code that calls the library in an application.

namespace Conformance;

use Hashids\Hashids;
use Hashids\HashidsInterface;
use Hashids\Math\MathInterface;
use Vinkla\Hashids\HashidsFactory;
use Vinkla\Hashids\HashidsManager;

/** Reads case files. */
final class Cases
{
    public const ROOT = __DIR__ . '/../..';

    public const LIBRARY = ['construct', 'encode', 'decode', 'hex', 'helpers'];

    public const BRIDGE = ['config', 'factory', 'manager', 'provider', 'facade'];

    /** @return list<array{group: string, case: array<string, mixed>}> */
    public static function load(array $groups): array
    {
        $out = [];
        foreach ($groups as $group) {
            $file = self::ROOT . '/cases/' . $group . '.json';
            $decoded = json_decode((string) file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);
            if (($decoded['group'] ?? null) !== $group) {
                throw new \RuntimeException("$file: its group isn't '$group'");
            }
            foreach ($decoded['cases'] as $case) {
                $out[] = ['group' => $group, 'case' => $case];
            }
        }

        return $out;
    }
}

/** The lane this process runs: `auto` (the image's own backend) or `alt` (the other one, forced). */
final class Lane
{
    public static function name(): string
    {
        $lane = getenv('HASHIDS_LANE') ?: 'auto';
        if (!in_array($lane, ['auto', 'alt'], true)) {
            throw new \RuntimeException("HASHIDS_LANE must be auto or alt, not '$lane'");
        }

        return $lane;
    }

    /** The math backend PHP picks in this process without forcing it: `gmp`, `bcmath` or `none`. */
    public static function automaticBackend(): string
    {
        if (extension_loaded('gmp')) {
            return 'gmp';
        }

        return extension_loaded('bcmath') ? 'bcmath' : 'none';
    }

    /** The backend the alt lane forces; '' in the auto lane. */
    public static function forcedBackend(): string
    {
        if (self::name() !== 'alt') {
            return '';
        }
        $forced = getenv('HASHIDS_FORCE_MATH') ?: '';
        if (!in_array($forced, ['gmp', 'bcmath'], true)) {
            throw new \RuntimeException('the alt lane needs HASHIDS_FORCE_MATH=gmp or bcmath');
        }
        if (!extension_loaded($forced)) {
            throw new \RuntimeException("the alt lane forces '$forced', whose extension isn't loaded");
        }

        return $forced;
    }

    /** Builds a Hashids the way this lane wants it. */
    public static function hashids(string $salt = '', int $minHashLength = 0, string $alphabet = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890'): Hashids
    {
        return self::name() === 'alt'
            ? new ProbeHashids($salt, $minHashLength, $alphabet)
            : new Hashids($salt, $minHashLength, $alphabet);
    }

    /** The factory the application uses in this lane. */
    public static function factory(): HashidsFactory
    {
        return self::name() === 'alt' ? new ProbeFactory() : new HashidsFactory();
    }

    /** The directory this lane writes to. */
    public static function outDir(): string
    {
        $dir = getenv('HASHIDS_OUT') ?: '';
        if ($dir === '') {
            throw new \RuntimeException('HASHIDS_OUT must name the directory the lane writes to');
        }
        if (!is_dir($dir)) {
            mkdir($dir, 0o755, true);
        }

        return rtrim($dir, '/');
    }
}

/** The alt lane's Hashids: the library with its math backend forced. */
final class ProbeHashids extends Hashids
{
    protected function getMathExtension(): MathInterface
    {
        return Lane::forcedBackend() === 'gmp' ? new \Hashids\Math\Gmp() : new \Hashids\Math\BCMath();
    }
}

/** The alt lane's factory, so connections built by the container use the forced backend too. */
final class ProbeFactory extends HashidsFactory
{
    protected function getClient(array $config): Hashids
    {
        return new ProbeHashids($config['salt'], $config['length'], $config['alphabet']);
    }
}

/** The manager with its inherited and protected methods exposed. */
final class ProbeManager extends HashidsManager
{
    public function callCreateConnection(array $config): Hashids
    {
        return $this->createConnection($config);
    }

    public function callMakeConnection(string $name): Hashids
    {
        return $this->makeConnection($name);
    }

    public function callGetNamedConfig(string $type, string $desc, string $name): array
    {
        return $this->getNamedConfig($type, $desc, $name);
    }

    public function callGetConfigName(): string
    {
        return $this->getConfigName();
    }
}

/** Reads a Hashids' protected state without a subclass, so the auto lane uses the library itself. */
final class Inspect
{
    public static function hashids(Hashids $hashids): array
    {
        // A closure bound into the library's scope reads protected properties, also the one PHP hasn't initialised.
        $read = \Closure::bind(
            function (string $name): mixed {
                $value = $this->$name ?? null;

                return is_object($value) ? get_class($value) : $value;
            },
            $hashids,
            Hashids::class,
        );
        $cacheSize = \Closure::bind(
            function (): int {
                return count($this->shuffledAlphabets ?? []);
            },
            $hashids,
            Hashids::class,
        )();

        return [
            'class' => get_class($hashids),
            'interface' => $hashids instanceof HashidsInterface,
            'math' => $read('math'),
            'salt' => $read('salt'),
            'min_hash_length' => $read('minHashLength'),
            'alphabet' => $read('alphabet'),
            'seps' => $read('seps'),
            'guards' => $read('guards'),
            'shuffle_cache_size' => $cacheSize,
        ];
    }

    public static function call(object $object, string $method, mixed ...$arguments): mixed
    {
        return (new \ReflectionMethod($object, $method))->invoke($object, ...$arguments);
    }
}

/** JSON helpers: PHP values to and from the fixture's JSON shapes. */
final class Json
{
    /** The fixture's form of a PHP return value: instances become handles, other bytes become hex. */
    public static function wrap(mixed $value, Handles $handles): mixed
    {
        if (is_object($value)) {
            return ['handle' => $handles->name($value)];
        }
        if (is_array($value)) {
            $out = [];
            foreach ($value as $key => $item) {
                $out[$key] = self::wrap($item, $handles);
            }

            return $out;
        }
        if (is_float($value)) {
            // PHP 8.4 prints 1.0 and PHP 8.5 prints 1 for the same float: a tag keeps fixtures identical.
            return ['php_float' => (string) $value];
        }
        if (is_string($value) && !mb_check_encoding($value, 'UTF-8')) {
            return ['bytes_hex' => bin2hex($value)];
        }

        return $value;
    }

    /** The PHP value of a case's argument: references, handles and byte strings are resolved. */
    public static function unwrap(mixed $value, Steps $steps): mixed
    {
        if (is_array($value)) {
            if (array_key_exists('$step', $value)) {
                return $steps->returned((int) $value['$step']);
            }
            if (array_key_exists('bytes_hex', $value)) {
                $bytes = hex2bin((string) $value['bytes_hex']);
                if ($bytes === false) {
                    throw new GeneratorFault('bytes_hex must be hexadecimal');
                }

                return $bytes;
            }
            if (array_key_exists('php_float', $value)) {
                return (float) $value['php_float'];
            }
            if (array_key_exists('handle', $value)) {
                return $steps->handles->object((string) $value['handle']);
            }
            $out = [];
            foreach ($value as $key => $item) {
                $out[$key] = self::unwrap($item, $steps);
            }

            return $out;
        }

        return $value;
    }

    /** Encodes a value as the fixture prints it. */
    public static function text(mixed $value): string
    {
        return json_encode($value, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE
            | JSON_UNESCAPED_LINE_TERMINATORS | JSON_INVALID_UTF8_SUBSTITUTE | JSON_THROW_ON_ERROR) . "\n";
    }
}

/** The instances of one case, named h1, h2, … in the order the case first sees them. */
final class Handles
{
    /** @var array<int, string> */
    private array $byId = [];

    /** @var array<string, object> */
    private array $byName = [];

    public function name(object $object): string
    {
        $id = spl_object_id($object);
        if (!isset($this->byId[$id])) {
            $name = 'h' . (count($this->byId) + 1);
            $this->byId[$id] = $name;
            $this->byName[$name] = $object;
        }

        return $this->byId[$id];
    }

    public function object(string $name): object
    {
        if (!isset($this->byName[$name])) {
            throw new GeneratorFault("no instance '$name' in this case yet");
        }

        return $this->byName[$name];
    }
}

/** The steps of one case and what they returned. */
final class Steps
{
    public readonly Handles $handles;

    /** @var list<array{raw: mixed, threw: bool}> */
    private array $results = [];

    public function __construct(?object $first)
    {
        $this->handles = new Handles();
        if ($first !== null) {
            $this->handles->name($first);
        }
    }

    public function record(mixed $raw, bool $threw): void
    {
        $this->results[] = ['raw' => $raw, 'threw' => $threw];
    }

    /** The PHP value an earlier step returned, for a `{"$step": n}` reference. */
    public function returned(int $index): mixed
    {
        if (!isset($this->results[$index])) {
            throw new GeneratorFault("no result for step $index; a reference only looks back");
        }
        if ($this->results[$index]['threw']) {
            throw new GeneratorFault("\$step refers to step $index, which threw");
        }

        return $this->results[$index]['raw'];
    }
}

/** Runs the library's steps. The bridge's runner adds its own operations. */
class Runner
{
    protected Steps $steps;
    private array $diagnostics = [];

    /** @return list<array<string, mixed>> the steps with their result in `php` */
    public function run(array $case, ?object $first): array
    {
        $this->steps = new Steps($first);
        $out = [];
        foreach ($case['steps'] as $step) {
            $out[] = $step + ['php' => $this->runStep($step)];
        }

        return $out;
    }

    /** @return array<string, mixed> `ok` or `throws`, and `diagnostics` when PHP warned */
    protected function runStep(array $step): array
    {
        // The target is a handle name, a handle object, or a reference to the step that returned it.
        $named = Json::unwrap($step['target'] ?? 'h1', $this->steps);
        $target = is_object($named) ? $named : $this->steps->handles->object((string) $named);
        $args = array_map(
            fn ($arg) => Json::unwrap($arg, $this->steps),
            array_key_exists('args', $step) ? $step['args'] : []
        );
        $this->diagnostics = [];
        $diagnostics = &$this->diagnostics;
        set_error_handler(static function (int $number, string $message) use (&$diagnostics): bool {
            $diagnostics[] = match ($number) {
                E_WARNING, E_CORE_WARNING, E_COMPILE_WARNING => 'Warning: ' . $message,
                E_NOTICE, E_USER_NOTICE => 'Notice: ' . $message,
                E_DEPRECATED, E_USER_DEPRECATED => 'Deprecated: ' . $message,
                default => 'Error: ' . $message,
            };

            return true;
        });
        try {
            $value = $this->call((string) $step['call'], $args, $target);
            $result = ['ok' => Json::wrap($value, $this->steps->handles)];
            $this->steps->record($value, false);
        } catch (GeneratorFault $error) {
            restore_error_handler();
            throw $error;
        } catch (\Throwable $error) {
            // PHP appends where a TypeError was raised and defined: paths differ between machines.
            $result = ['throws' => ['class' => get_class($error), 'message' => preg_replace('/, called in .*/s', '', $error->getMessage())]];
            $this->steps->record(null, true);
        }
        restore_error_handler();
        if ($this->diagnostics !== []) {
            $result['diagnostics'] = $this->diagnostics;
        }

        return $result;
    }

    protected function call(string $operation, array $args, object $target): mixed
    {
        $hashids = static function () use ($target): Hashids {
            if (!$target instanceof Hashids) {
                throw new GeneratorFault('this operation needs a Hashids as its target');
            }

            return $target;
        };

        return match ($operation) {
            'construct' => Lane::hashids(...$args),
            'encode' => $hashids()->encode(...$args),
            'decode' => $hashids()->decode(...$args),
            'encode_hex' => $hashids()->encodeHex(...$args),
            'decode_hex' => $hashids()->decodeHex(...$args),
            'inspect' => Inspect::hashids($hashids()),
            'shuffle' => Inspect::call($hashids(), 'shuffle', ...$args),
            'hash' => Inspect::call($hashids(), 'hash', ...$args),
            'unhash' => self::plain(Inspect::call($hashids(), 'unhash', ...$args)),
            'multi_byte_split' => Inspect::call($hashids(), 'multiByteSplit', ...$args),
            'detect_encoding' => mb_detect_encoding($args[0]),
            'constants' => ['GUARD_DIV' => Hashids::GUARD_DIV, 'SEP_DIV' => Hashids::SEP_DIV],
            'new_math' => self::newMath(...$args),
            'add', 'multiply', 'divide', 'mod', 'greater_than', 'intval', 'strval', 'get' => $this->math($operation, $args, $target),
            'same' => $args[0] === $args[1],
            default => throw new GeneratorFault("unknown operation '$operation'"),
        };
    }

    private function math(string $operation, array $args, object $target): mixed
    {
        if (!$target instanceof MathInterface) {
            throw new GeneratorFault('this operation needs a math object as its target');
        }
        $result = match ($operation) {
            'add' => $target->add($args[0], $args[1]),
            'multiply' => $target->multiply($args[0], $args[1]),
            'divide' => $target->divide($args[0], $args[1]),
            'mod' => $target->mod($args[0], $args[1]),
            'greater_than' => $target->greaterThan($args[0], $args[1]),
            'intval' => $target->intval($args[0]),
            'strval' => $target->strval($args[0]),
            'get' => $target->get($args[0]),
        };

        return self::plain($result);
    }

    private static function newMath(string $backend): MathInterface
    {
        return match ($backend) {
            'gmp' => new \Hashids\Math\Gmp(),
            'bcmath' => new \Hashids\Math\BCMath(),
            default => throw new GeneratorFault("unknown math backend '$backend'"),
        };
    }

    /** A GMP number as its decimal string; everything else as it is. */
    private static function plain(mixed $value): mixed
    {
        return $value instanceof \GMP ? gmp_strval($value) : $value;
    }
}

/** A mistake in a case or in this generator. PHP's own exceptions, LogicException included, are results. */
final class GeneratorFault extends \RuntimeException
{
}
