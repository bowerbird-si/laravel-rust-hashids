<?php

// The alt lane's factory. PHP's HashidsFactory is declared strict, so a numeric-string length or an integer
// salt is a TypeError there; this file is strict for the same reason. (Whether a call is strict is decided
// by the file that makes it.)

declare(strict_types=1);

namespace Conformance;

use Hashids\Hashids;
use Vinkla\Hashids\HashidsFactory;

/** The alt lane's factory, so connections built by the container use the forced backend too. */
final class ProbeFactory extends HashidsFactory
{
    protected function getClient(array $config): Hashids
    {
        return new ProbeHashids($config['salt'], $config['length'], $config['alphabet']);
    }
}
