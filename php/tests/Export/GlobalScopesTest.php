<?php

namespace BinarCode\RestifyRustMigrate\Tests\Export;

use BinarCode\RestifyRustMigrate\Export\ModelExporter;
use BinarCode\RestifyRustMigrate\Export\Sources;
use BinarCode\RestifyRustMigrate\Tests\Oracle\OracleTestCase;
use Illuminate\Database\Eloquent\Attributes\ScopedBy;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\ModelInspector;
use Illuminate\Database\Eloquent\Scope;
use Illuminate\Database\Eloquent\SoftDeletes;

/**
 * `restify:export` lists each model's global scopes, so the import can see the rows a model hides by default.
 */
class GlobalScopesTest extends OracleTestCase
{
    public function test_it_names_every_global_scope_but_soft_deletes(): void
    {
        $exporter = new ModelExporter(new Sources(dirname(__DIR__, 2)), app(ModelInspector::class));

        $this->assertSame(
            [PublishedScope::class, 'published'],
            $exporter->describe(ScopedArticle::class)['global_scopes'],
        );
    }

    public function test_a_model_without_scopes_has_an_empty_list(): void
    {
        $exporter = new ModelExporter(new Sources(dirname(__DIR__, 2)), app(ModelInspector::class));

        $this->assertSame([], $exporter->describe(UnscopedArticle::class)['global_scopes']);
    }
}

class PublishedScope implements Scope
{
    public function apply(Builder $builder, Model $model): void
    {
        $builder->whereNotNull('published_at');
    }
}

#[ScopedBy(PublishedScope::class)]
class ScopedArticle extends Model
{
    use SoftDeletes;

    protected $table = 'articles';

    protected static function booted(): void
    {
        static::addGlobalScope('published', fn (Builder $builder) => $builder->where('draft', false));
    }
}

class UnscopedArticle extends Model
{
    protected $table = 'articles';
}
