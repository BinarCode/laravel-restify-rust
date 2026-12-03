<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Document;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

/**
 * Anyone reads and uploads documents; only admins change them, remove one of their files, or delete them.
 */
class DocumentPolicy
{
    public function allowRestify(User $user): bool
    {
        return true;
    }

    public function show(User $user, Document $document): bool
    {
        return true;
    }

    public function store(User $user): bool
    {
        return true;
    }

    public function storeBulk(User $user): bool
    {
        return true;
    }

    public function update(User $user, Document $document): bool
    {
        return $user->isAdmin();
    }

    public function delete(User $user, Document $document): bool
    {
        return $user->isAdmin();
    }
}
