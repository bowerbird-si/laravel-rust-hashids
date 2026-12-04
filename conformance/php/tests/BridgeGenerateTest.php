<?php

// Runs the bridge's cases (config, factory, manager, provider, facade) through vinkla/hashids on a fresh
// Laravel application per case and writes each group's results to the lane's output directory.

namespace Conformance;

use Hashids\Hashids;
use Illuminate\Contracts\Config\Repository;
use Illuminate\Support\ServiceProvider;
use Orchestra\Testbench\TestCase;
use PHPUnit\Framework\Attributes\DataProvider;
use Vinkla\Hashids\Facades\Hashids as HashidsFacade;
use Vinkla\Hashids\HashidsFactory;
use Vinkla\Hashids\HashidsServiceProvider;

/** The bridge's operations on top of the library's. */
final class BridgeRunner extends Runner
{
    public function __construct(private readonly \Illuminate\Foundation\Application $app)
    {
    }

    protected function call(string $operation, array $args, object $target): mixed
    {
        $manager = static function () use ($target): \Vinkla\Hashids\HashidsManager {
            if (!$target instanceof \Vinkla\Hashids\HashidsManager) {
                throw new GeneratorFault('this operation needs a manager as its target');
            }

            return $target;
        };

        return match ($operation) {
            'config_get' => $target instanceof Repository
                ? $target->get($args[0] ?? null)
                : $this->app['config']->get($args[0] ?? 'hashids'),
            'factory_make' => $target->make($args[0]),
            'manager_new' => new ProbeManager($this->app['config'], $this->app['hashids.factory']),
            'manager_connection' => $manager()->connection($args[0] ?? null),
            'manager_reconnect' => $manager()->reconnect($args[0] ?? null),
            'manager_disconnect' => $manager()->disconnect($args[0] ?? null),
            'manager_connection_config' => $manager()->getConnectionConfig($args[0] ?? null),
            'manager_default_get' => $manager()->getDefaultConnection(),
            'manager_default_set' => $manager()->setDefaultConnection($args[0]),
            'manager_extend' => $this->extend($manager(), $args[0]),
            'manager_connections' => array_keys($manager()->getConnections()),
            'manager_call' => $manager()->{$args[0]}(...array_slice($args, 1)),
            'manager_config' => $manager()->getConfig(),
            'manager_factory' => $manager()->getFactory(),
            'manager_config_name' => $manager()->callGetConfigName(),
            'manager_named_config' => $manager()->callGetNamedConfig($args[0], $args[1], $args[2]),
            'manager_make_connection' => $manager()->callMakeConnection($args[0]),
            'manager_create_connection' => $manager()->callCreateConnection($args[0]),
            'provider_resolve' => $this->app[$args[0]],
            'provider_provides' => (new HashidsServiceProvider($this->app))->provides(),
            'provider_publish_paths' => $this->publishPaths(),
            'facade_call' => HashidsFacade::{$args[0]}(...array_slice($args, 1)),
            'alias_call' => \Hashids::{$args[0]}(...array_slice($args, 1)),
            'provider_composer_extra' => $this->composerExtra(),
            'handle_class' => get_class($target),
            default => parent::call($operation, $args, $target),
        };
    }

    /** Registers a resolver that returns a Hashids whose salt records its name, its binding and its config. */
    private function extend(\Vinkla\Hashids\HashidsManager $manager, string $name): mixed
    {
        $manager->extend($name, function (array $config) use ($name) {
            return new ProbeHashids('bound:' . get_class($this) . ':' . $name . ':' . ($config['driver'] ?? '-') . ':' . ($config['name'] ?? '-'));
        });
        return null;
    }

    /** The `extra.laravel` section of the installed package's composer.json. */
    private function composerExtra(): array
    {
        $composer = json_decode((string) file_get_contents(dirname(__DIR__) . '/vendor/vinkla/hashids/composer.json'), true, flags: JSON_THROW_ON_ERROR);

        return $composer['extra'] ?? [];
    }

    /** What `vendor:publish` would copy for this provider, with paths relative to the vendor directory. */
    private function publishPaths(): array
    {
        $vendor = dirname(__DIR__) . '/vendor/';
        $out = [];
        foreach (ServiceProvider::pathsToPublish(HashidsServiceProvider::class) as $source => $destination) {
            $out[str_replace($vendor, 'vendor/', $source)] = [
                'to' => str_replace($vendor, 'vendor/', $destination),
                'sha256' => hash_file('sha256', $source),
            ];
        }

        return $out;
    }
}

final class BridgeGenerateTest extends TestCase
{
    /** @var array<string, list<array<string, mixed>>> */
    private static array $done = [];

    protected function getPackageProviders($app): array
    {
        return [HashidsServiceProvider::class];
    }

    protected function getPackageAliases($app): array
    {
        return ['Hashids' => HashidsFacade::class];
    }

    protected function defineEnvironment($app): void
    {
        $case = $this->providedData()[1] ?? null;
        foreach (($case['app_config'] ?? []) as $key => $value) {
            $app['config']->set($key, $value);
        }
    }

    protected function setUp(): void
    {
        parent::setUp();
        if (Lane::name() === 'alt') {
            $this->app->singleton('hashids.factory', fn () => new ProbeFactory());
            $this->app->alias('hashids.factory', HashidsFactory::class);
        }
    }

    public static function tearDownAfterClass(): void
    {
        $dir = Lane::outDir() . '/cases';
        if (!is_dir($dir)) {
            mkdir($dir, 0o755, true);
        }
        foreach (Cases::BRIDGE as $group) {
            file_put_contents("$dir/$group.json", Json::text([
                'format_version' => 1,
                'group' => $group,
                'cases' => self::$done[$group] ?? [],
            ]));
        }
    }

    /** @return iterable<string, array{string, array<string, mixed>}> */
    public static function cases(): iterable
    {
        foreach (Cases::load(Cases::BRIDGE) as ['group' => $group, 'case' => $case]) {
            yield "$group/{$case['id']}" => [$group, $case];
        }
    }

    #[DataProvider('cases')]
    public function test_case(string $group, array $case): void
    {
        $manager = $this->app['hashids'];
        $steps = (new BridgeRunner($this->app))->run($case, $manager);
        self::$done[$group][] = array_merge($case, ['steps' => $steps]);
        $this->assertTrue(true);
    }
}
