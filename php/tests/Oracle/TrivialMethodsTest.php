<?php

namespace BinarCode\RestifyRustMigrate\Tests\Oracle;

use BinarCode\RestifyRustMigrate\Export\Sources;
use PHPUnit\Framework\TestCase;
use ReflectionMethod;

/**
 * `restify:export` marks the methods whose body a generator left as it was, so `restify:import` writes no task for
 * them: a query hook that only returns its query, a policy method that only returns `true`, or a method that only
 * calls its parent.
 */
class TrivialMethodsTest extends TestCase
{
    public function test_it_names_each_body_a_generator_leaves(): void
    {
        $sources = new Sources(dirname(__DIR__, 2));
        $trivial = fn (string $method): ?string => $sources->trivial(new ReflectionMethod(TrivialMethods::class, $method));

        $this->assertSame('returns_argument', $trivial('indexQuery'));
        $this->assertSame('returns_true', $trivial('show'));
        $this->assertSame('returns_false', $trivial('storeBulk'));
        $this->assertSame('calls_parent', $trivial('mainQuery'));
        $this->assertSame('calls_parent', $trivial('stored'));

        $this->assertNull($trivial('update'), 'A body that decides something is code to translate.');
        $this->assertNull($trivial('showQuery'), 'Returning something other than a parameter is code to translate.');
        $this->assertNull($trivial('parentWithOtherArguments'));
        $this->assertNull($trivial('nothing'), 'An empty body is not one the generators leave.');
    }

    public function test_the_export_lists_it_with_each_method(): void
    {
        $methods = array_column((new Sources(dirname(__DIR__, 2)))->appMethods(TrivialMethods::class), 'trivial', 'name');

        $this->assertSame('returns_argument', $methods['indexQuery']);
        $this->assertNull($methods['update']);
    }
}

class TrivialMethodsParent
{
    public static function mainQuery($request, $query)
    {
        return $query;
    }

    public function stored($resource, $request): void {}

    public function parentWithOtherArguments($request, $query)
    {
        return $query;
    }
}

class TrivialMethods extends TrivialMethodsParent
{
    /**
     * Build an "index" query for the given repository.
     */
    public static function indexQuery($request, $query)
    {
        // Comments don't count.
        return $query;
    }

    public static function mainQuery($request, $query)
    {
        return parent::mainQuery($request, $query);
    }

    public static function showQuery($request, $query)
    {
        return $query->where('published', true);
    }

    public function stored($resource, $request): void
    {
        parent::stored($resource, $request);
    }

    public function parentWithOtherArguments($request, $query)
    {
        return parent::parentWithOtherArguments($request, $query->latest());
    }

    public function show($user, $post): bool
    {
        return true;
    }

    public function storeBulk($user): bool
    {
        return false;
    }

    public function update($user, $post): bool
    {
        return $post->user_id === $user->id;
    }

    public function nothing(): void {}
}
