package morecat

import com.auth0.jwt.JWT
import com.auth0.jwt.algorithms.Algorithm
import com.google.cloud.firestore.{Firestore, FirestoreOptions}
import java.security.KeyPairGenerator
import java.security.interfaces.{RSAPrivateKey, RSAPublicKey}
import java.time.Instant
import java.util.UUID
import scala.jdk.CollectionConverters.*
import zio.{Ref, ZIO}
import zio.http.*
import zio.json.*
import zio.test.*

object DraftRouteSuite extends ZIOSpecDefault:
  private final case class Draft(articleId: String, title: String, body: String, sequence: Long)
      derives JsonDecoder
  private final case class CreatedDraft(articleId: String) derives JsonDecoder

  def spec =
    suite("Draft routes")(
      test("GET /api/drafts without authorization returns HTTP 401 without loading drafts") {
        for
          calls <- Ref.make(0)
          routes = Main.routesWithTokenVerification(
            _ => ZIO.succeed(true),
            loadDrafts = Some(calls.update(_ + 1).as(Map.empty))
          )
          response <- routes.run(Method.GET, Path.decode("/api/drafts"))
          callCount <- calls.get
        yield assertTrue(response.status == Status.Unauthorized, callCount == 0)
      },
      test("GET /api/drafts returns the latest Firestore drafts as JSON for the author") {
        for
          fixture <- authorDraftRoutes
          (routes, authorization, _) = fixture
          response <- routes.run(Method.GET, Path.decode("/api/drafts"), authorization)
          body <- response.body.asString
          drafts = body.fromJson[List[Draft]]
        yield assertTrue(
          response.status == Status.Ok,
          isJson(response),
          drafts.map(_.sortBy(_.articleId)) == Right(
            List(
              Draft("article-a", "A title", "A body", 2L),
              Draft("article-b", "B title", "B body", 1L)
            )
          )
        )
      } @@ TestAspect.ifEnvSet("FIRESTORE_EMULATOR_HOST"),
      test("GET /api/drafts/{articleId} returns the requested latest Firestore draft as JSON") {
        for
          fixture <- authorDraftRoutes
          (routes, authorization, _) = fixture
          response <- routes.run(Method.GET, Path.decode("/api/drafts/article-a"), authorization)
          body <- response.body.asString
          draft = body.fromJson[Draft]
        yield assertTrue(
          response.status == Status.Ok,
          isJson(response),
          draft == Right(Draft("article-a", "A title", "A body", 2L))
        )
      } @@ TestAspect.ifEnvSet("FIRESTORE_EMULATOR_HOST"),
      test("POST /api/drafts rejects NUL in the title with HTTP 400 without saving") {
        assertRejected(Method.POST, "タイトル\u0000テスト", "正常な本文")
      },
      test("POST /api/drafts rejects NUL in the body with HTTP 400 without saving") {
        assertRejected(Method.POST, "正常なタイトル", "本文\u0000テスト")
      },
      test("PUT /api/drafts/{articleId} rejects NUL in the title with HTTP 400 without saving") {
        assertRejected(Method.PUT, "タイトル\u0000テスト", "正常な本文")
      },
      test("PUT /api/drafts/{articleId} rejects NUL in the body with HTTP 400 without saving") {
        assertRejected(Method.PUT, "正常なタイトル", "本文\u0000テスト")
      },
      test("POST /api/drafts creates an article with an empty title and body for the author") {
        for
          fixture <- authorDraftRoutes
          (routes, authorization, firestore) = fixture
          response <- routes.run(
            Method.POST,
            Path.decode("/api/drafts"),
            authorization ++ Headers(Header.ContentType(MediaType.application.json)),
            Body.fromString("""{"title":"","body":""}""")
          )
          body <- response.body.asString
          created = body.fromJson[CreatedDraft].toOption.filter(_.articleId.nonEmpty)
          event <- ZIO
            .foreach(created) { draft =>
              ZIO.attemptBlocking {
                val events = firestore
                  .collection("articles")
                  .document(draft.articleId)
                  .collection("events")
                  .get()
                  .get()
                  .getDocuments
                Option.when(events.size() == 1)(events.get(0))
              }
            }
            .map(_.flatten)
        yield assertTrue(
          response.status == Status.Created,
          isJson(response),
          created.nonEmpty,
          event.exists(_.getString("type") == "DraftSaved"),
          event.exists(_.getLong("sequence") == 1L),
          event.exists(_.getString("title") == ""),
          event.exists(_.getString("body") == "")
        )
      } @@ TestAspect.ifEnvSet("FIRESTORE_EMULATOR_HOST"),
      test(
        "PUT /api/drafts/{articleId} returns HTTP 409 for a stale sequence without changing history"
      ) {
        for
          fixture <- authorDraftRoutes
          (routes, authorization, firestore) = fixture
          before <- articleHistory(firestore, "article-a")
          response <- routes.run(
            Method.PUT,
            Path.decode("/api/drafts/article-a"),
            authorization ++ Headers(Header.ContentType(MediaType.application.json)),
            Body.fromString("""{"expectedSequence":1,"title":"Stale title","body":"Stale body"}""")
          )
          after <- articleHistory(firestore, "article-a")
        yield assertTrue(
          response.status == Status.Conflict,
          before.map(_._1) == List("1", "2"),
          after == before
        )
      } @@ TestAspect.ifEnvSet("FIRESTORE_EMULATOR_HOST"),
      test("PUT /api/drafts/{articleId} returns the updated draft and appends one event") {
        for
          fixture <- authorDraftRoutes
          (routes, authorization, firestore) = fixture
          before <- articleHistory(firestore, "article-a")
          response <- routes.run(
            Method.PUT,
            Path.decode("/api/drafts/article-a"),
            authorization ++ Headers(Header.ContentType(MediaType.application.json)),
            Body.fromString(
              """{"expectedSequence":2,"title":"Updated title","body":"Updated body"}"""
            )
          )
          body <- response.body.asString
          draft = body.fromJson[Draft]
          after <- articleHistory(firestore, "article-a")
          appended = after.lastOption.map(_._2)
        yield assertTrue(
          response.status == Status.Ok,
          isJson(response),
          draft == Right(Draft("article-a", "Updated title", "Updated body", 3L)),
          after.map(_._1) == List("1", "2", "3"),
          after.take(2) == before,
          appended.exists(_.get("type") == "DraftSaved"),
          appended.exists(_.get("sequence") == java.lang.Long.valueOf(3L)),
          appended.exists(_.get("title") == "Updated title"),
          appended.exists(_.get("body") == "Updated body")
        )
      } @@ TestAspect.ifEnvSet("FIRESTORE_EMULATOR_HOST")
    )

  private final case class Update(title: String, body: String, expectedSequence: Long)
      derives JsonEncoder

  private def assertRejected(method: Method, title: String, body: String) =
    val (path, json) =
      if method == Method.PUT then ("/api/drafts/article-a", Update(title, body, 1L).toJson)
      else ("/api/drafts", Map("title" -> title, "body" -> body).toJson)
    for
      auth <- authorCredentials
      (verifier, authorization) = auth
      calls <- Ref.make(0)
      routes = Main.routesWithTokenVerification(
        verifier.verify,
        createDraft = Some((_, _, _) => calls.update(_ + 1)),
        updateDraft = Some((_, _, _, _) => calls.update(_ + 1).as(Right(2L)))
      )
      response <- routes.run(
        method,
        Path.decode(path),
        authorization ++ Headers(Header.ContentType(MediaType.application.json)),
        Body.fromString(json)
      )
      callCount <- calls.get
    yield assertTrue(response.status == Status.BadRequest, callCount == 0)

  private def isJson(response: Response): Boolean =
    response.header(Header.ContentType).exists(_.mediaType == MediaType.application.json)

  private def articleHistory(firestore: Firestore, articleId: String) =
    ZIO.attemptBlocking {
      firestore
        .collection("articles")
        .document(articleId)
        .collection("events")
        .orderBy("sequence")
        .get()
        .get()
        .getDocuments
        .asScala
        .toList
        .map(event => event.getId -> event.getData)
    }

  private def authorDraftRoutes =
    for
      firestore <- ZIO.acquireRelease(
        ZIO.attempt {
          FirestoreOptions
            .newBuilder()
            .setProjectId(s"demo-morecat-${UUID.randomUUID().toString.take(8)}")
            .setEmulatorHost(sys.env("FIRESTORE_EMULATOR_HOST"))
            .build()
            .getService
        }
      )(client => ZIO.attemptBlocking(client.close()).orDie)
      store = new FirestoreDraftEventStore(firestore)
      _ <- store.saveNewDraft("article-a", "A old title", "A old body")
      saved <- store.saveDraft("article-a", 1L, "A title", "A body")
      _ <- ZIO
        .fail(new IllegalStateException(s"Expected to save draft sequence 2, got $saved"))
        .unless(saved == Right(2L))
      _ <- store.saveNewDraft("article-b", "B title", "B body")
      auth <- authorCredentials
      (verifier, authorization) = auth
      routes = Main.routesWithTokenVerification(
        verifier.verify,
        loadDrafts = Some(store.listDrafts),
        loadDraft = Some(store.restoreDraft),
        createDraft = Some(store.saveNewDraft),
        updateDraft = Some(store.saveDraft)
      )
    yield (routes, authorization, firestore)

  private def authorCredentials =
    for
      keyPair <- ZIO.attempt {
        val generator = KeyPairGenerator.getInstance("RSA")
        generator.initialize(2048)
        generator.generateKeyPair()
      }
      publicKey = keyPair.getPublic.asInstanceOf[RSAPublicKey]
      issuer = "https://example.auth0.com/"
      audience = "https://api.morecat.example"
      author = "auth0|author"
      verifier = AuthorTokenVerifier.fromPublicKey(publicKey, issuer, audience, author)
      token <- ZIO.attempt {
        JWT
          .create()
          .withIssuer(issuer)
          .withAudience(audience)
          .withSubject(author)
          .withExpiresAt(Instant.now().plusSeconds(300))
          .sign(Algorithm.RSA256(publicKey, keyPair.getPrivate.asInstanceOf[RSAPrivateKey]))
      }
    yield (verifier, Headers("Authorization", s"Bearer $token"))
