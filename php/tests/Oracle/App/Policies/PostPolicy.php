<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

/**
 * Anyone logged in reads published posts and their own drafts. Authors change their own posts, admins change any.
 * Bulk writes are for admins only.
 */
class PostPolicy
{
    public function allowRestify(User $user): bool
    {
        return true;
    }

    public function show(User $user, Post $post): bool
    {
        return $user->isAdmin() || $post->user_id === $user->id || $post->published_at !== null;
    }

    public function store(User $user): bool
    {
        return true;
    }

    public function storeBulk(User $user): bool
    {
        return $user->isAdmin();
    }

    public function update(User $user, Post $post): bool
    {
        return $user->isAdmin() || $post->user_id === $user->id;
    }

    public function updateBulk(User $user, Post $post): bool
    {
        return $user->isAdmin();
    }

    public function delete(User $user, Post $post): bool
    {
        return $user->isAdmin() || ($post->user_id === $user->id && ! $post->featured);
    }

    public function deleteBulk(User $user, Post $post): bool
    {
        return $user->isAdmin();
    }
}
