<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Providers;

use Binaryk\LaravelRestify\Restify;
use Binaryk\LaravelRestify\RestifyApplicationServiceProvider;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Comment;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Document;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Label;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Note;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Tag;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Team;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\CommentPolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\DocumentPolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\LabelPolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\NotePolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\PostPolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\TagPolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\TeamPolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Policies\UserPolicy;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\ArticleRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\BulletinRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\CommentRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\DocumentRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\LabelRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\NoteRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\PostRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\TagRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\TeamRepository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\UserRepository;
use Illuminate\Database\Eloquent\Relations\Relation;
use Illuminate\Support\Facades\Gate;

/**
 * The application's Restify provider, as `restify:setup` publishes it, for the oracle's blog.
 */
class RestifyServiceProvider extends RestifyApplicationServiceProvider
{
    public function boot()
    {
        // The names Laravel for Rust stores by default, so both sides read the same `tokenable_type`.
        Relation::enforceMorphMap([
            'user' => User::class,
            'post' => Post::class,
            'comment' => Comment::class,
            'tag' => Tag::class,
            'team' => Team::class,
            'note' => Note::class,
        ]);

        Gate::policy(User::class, UserPolicy::class);
        Gate::policy(Post::class, PostPolicy::class);
        Gate::policy(Comment::class, CommentPolicy::class);
        Gate::policy(Tag::class, TagPolicy::class);
        Gate::policy(Label::class, LabelPolicy::class);
        Gate::policy(Team::class, TeamPolicy::class);
        Gate::policy(Note::class, NotePolicy::class);
        Gate::policy(Document::class, DocumentPolicy::class);

        parent::boot();
    }

    /**
     * Everyone may use Restify, guests included, except Mallory; the policies decide the rest. A guest only gets
     * this far on a public repository's routes, which run without `auth:sanctum`.
     */
    protected function gate(): void
    {
        Gate::define('viewRestify', fn (?User $user): bool => $user?->email !== 'mallory@example.com');
    }

    protected function repositories(): void
    {
        Restify::repositories([
            UserRepository::class,
            PostRepository::class,
            CommentRepository::class,
            TagRepository::class,
            ArticleRepository::class,
            BulletinRepository::class,
            LabelRepository::class,
            TeamRepository::class,
            NoteRepository::class,
            DocumentRepository::class,
        ]);
    }
}
