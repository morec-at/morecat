package morecat

import com.google.cloud.firestore.FirestoreOptions
import java.util.{Map as JavaMap, UUID}
import zio.*
import zio.test.*

object FirestoreDraftEventStoreSuite extends ZIOSpecDefault:
  def spec =
    suite("Firestore draft events")(
      test("stores an event with an empty title and body for a new draft") {
        for
          firestore <- emulatorClient
          articleId <- ZIO.succeed(UUID.randomUUID().toString)
          store = new FirestoreDraftEventStore(firestore)
          _ <- store.saveNewDraft(articleId, title = "", body = "")
          history <- ZIO.attemptBlocking(
            firestore.collection("articles").document(articleId).collection("events").get().get()
          )
          events = history.getDocuments
          event = Option.when(events.size() == 1)(events.get(0))
        yield assertTrue(
          events.size() == 1,
          event.exists(_.getString("type") == "DraftSaved"),
          event.exists(_.getLong("sequence") == 1L),
          event.exists(_.getString("title") == ""),
          event.exists(_.getString("body") == "")
        )
      },
      test("restores the title, body, and sequence from the latest saved draft event") {
        for
          firestore <- emulatorClient
          articleId <- ZIO.succeed(UUID.randomUUID().toString)
          events = firestore.collection("articles").document(articleId).collection("events")
          _ <- ZIO.attemptBlocking(
            events.document("2").create(savedDraft(2L, "New title", "New body")).get()
          )
          _ <- ZIO.attemptBlocking(
            events.document("1").create(savedDraft(1L, "Old title", "Old body")).get()
          )
          draft <- new FirestoreDraftEventStore(firestore).restoreDraft(articleId)
        yield assertTrue(draft.contains(RestoredDraft("New title", "New body", 2L)))
      },
      test("rejects a stale sequence and keeps the saved history intact") {
        for
          firestore <- emulatorClient
          articleId <- ZIO.succeed(UUID.randomUUID().toString)
          events = firestore.collection("articles").document(articleId).collection("events")
          first = savedDraft(1L, "First title", "First body")
          second = savedDraft(2L, "Second title", "Second body")
          _ <- ZIO.attemptBlocking(events.document("1").create(first).get())
          _ <- ZIO.attemptBlocking(events.document("2").create(second).get())
          result <- new FirestoreDraftEventStore(firestore)
            .saveDraft(articleId, 1L, "Stale title", "Stale body")
          history <- ZIO.attemptBlocking(events.orderBy("sequence").get().get().getDocuments)
        yield assertTrue(
          result == Left(DraftRevisionConflict(2L)),
          history.size() == 2,
          history.get(0).getData == first,
          history.get(1).getData == second
        )
      },
      test("appends the next event when the expected sequence matches") {
        for
          firestore <- emulatorClient
          articleId <- ZIO.succeed(UUID.randomUUID().toString)
          store = new FirestoreDraftEventStore(firestore)
          _ <- store.saveNewDraft(articleId, "First title", "First body")
          result <- store.saveDraft(articleId, 1L, "Second title", "Second body")
          restored <- store.restoreDraft(articleId)
        yield assertTrue(
          result == Right(2L),
          restored.contains(RestoredDraft("Second title", "Second body", 2L))
        )
      },
      test("lists the latest saved draft for each article") {
        for
          projectId <- ZIO.succeed(s"demo-morecat-${UUID.randomUUID().toString.take(8)}")
          firestore <- emulatorClientFor(projectId)
          articles = firestore.collection("articles")
          articleA = articles.document("article-a").collection("events")
          articleB = articles.document("article-b").collection("events")
          _ <- ZIO.attemptBlocking(
            articleA.document("1").create(savedDraft(1L, "A old title", "A old body")).get()
          )
          _ <- ZIO.attemptBlocking(
            articleA.document("2").create(savedDraft(2L, "A title", "A body")).get()
          )
          _ <- ZIO.attemptBlocking(
            articleB.document("1").create(savedDraft(1L, "B title", "B body")).get()
          )
          drafts <- new FirestoreDraftEventStore(firestore).listDrafts
        yield assertTrue(
          drafts == Map(
            "article-a" -> RestoredDraft("A title", "A body", 2L),
            "article-b" -> RestoredDraft("B title", "B body", 1L)
          )
        )
      }
    ) @@ TestAspect.ifEnvSet("FIRESTORE_EMULATOR_HOST")

  private def emulatorClient = emulatorClientFor("demo-morecat")

  private def emulatorClientFor(projectId: String) =
    ZIO.acquireRelease(
      ZIO.attempt {
        FirestoreOptions
          .newBuilder()
          .setProjectId(projectId)
          .setEmulatorHost(sys.env("FIRESTORE_EMULATOR_HOST"))
          .build()
          .getService
      }
    )(client => ZIO.attemptBlocking(client.close()).orDie)

  private def savedDraft(sequence: Long, title: String, body: String) =
    JavaMap.of[String, AnyRef](
      "type",
      "DraftSaved",
      "sequence",
      java.lang.Long.valueOf(sequence),
      "title",
      title,
      "body",
      body
    )
